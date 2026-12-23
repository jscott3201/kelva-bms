//! The thread that makes engines, so that neither a scan thread nor the start of the node waits for one.
//!
//! An instance [starts](crate::instance::Instance::start) without an engine and orders one in an [`OrderBook`]. After a
//! panic it orders another. The [`Loader`] takes one order after the other and hands each engine over, and the instance
//! finds it in its next frame. An instance has one order open at most, so there are never more than there are instances.
//!
//! The engines that a scan thread makes itself are those of a rule that starts fresh: one in the frame that finds a gap,
//! and another in the next one after a late frame ([`crate::instance`], "Runs").
//!
//! # Nobody waits for a loader
//!
//! An instance puts its order into a queue of the standard library that takes any number, and looks for its engine
//! without waiting. The book has a lock, and only loaders take it. None holds it while it makes an engine, and one that
//! waits for an order lets go of it when another starts.
//!
//! # A loader that ends
//!
//! The book outlives it, so another one goes on with the orders that are left. The order that a loader is at is marked as
//! under way. A loader that starts and finds a mark takes neither that order again nor any other for the same revision of
//! the program, now or later: their instances are [parked](Parked::EngineBuildStalled). Whatever ended the loader before
//! it, a program that hangs one would hang the next one too. It holds until the node starts again. The instances of the
//! program that run go on. When one of them starts fresh after a gap, the scan thread still makes its engine (AIO-756).
//!
//! One loader works at a time, and it is the last one that was started. What an earlier one still makes is dropped. An
//! order that an earlier one hears of only then stays in the book, as the first that the next one takes.
//! Nothing starts a second one in the node yet (AIO-756).
//!
//! An order comes with its program read and checked, so it is marked when it is taken. Whatever a loader reads for an
//! order one day, it has to read before it marks it. Otherwise a slow disk would park a good rule.
//!
//! # A panic
//!
//! One while an engine is made is caught. The instance is told, and counts it as its own.
//!
//! # A loader that hangs
//!
//! It marks its [`Heartbeat`] between two orders, and once a second while it has none.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kelva_base::supervision::Heartbeat;

use crate::boundary::{contain, drop_inside, let_go};
#[cfg(doc)]
use crate::frame::Parked;
use crate::rule::{Made, Program, ProgramKey};

/// The longest wait for an order, after which a loader marks its heartbeat again.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// The orders for engines. A clone is the same book. The [`Loader`]s work from it, and instances order in it.
#[derive(Clone, Debug)]
pub struct OrderBook {
    orders: Orders,
    shared: Arc<Shared>,
}

/// What the loaders of a book share.
#[derive(Debug)]
struct Shared {
    /// The number of the loader that works. Each one that starts takes the next. It is no part of the book, so that one
    /// that waits for an order with the book open sees that it is over.
    turn: AtomicU64,
    /// Only a loader locks it. It holds the lock while it waits for an order, and never while it makes an engine.
    book: Mutex<Book>,
}

/// Where an instance orders. It does not keep the book.
#[derive(Clone, Debug)]
pub(crate) struct Orders(Sender<Asked>);

#[derive(Debug)]
enum Asked {
    For(Order),
    /// For nothing. It wakes a loader that waits.
    Nothing,
}

/// An order for an engine.
///
/// It is gone when something was handed over, or when its instance is gone or parked. What a restart needs besides
/// belongs in here (AIO-196).
#[derive(Debug)]
struct Order {
    program: Arc<Program>,
    /// It has room for what is handed over, so no loader waits for the instance.
    to: SyncSender<Handed>,
    /// Whether somebody still has the ticket.
    ticket: Weak<()>,
}

/// What an instance has of its order. What nobody took out of it is dropped with it.
pub(crate) struct Ticket {
    handed: Receiver<Handed>,
    _open: Arc<()>,
}

/// What comes of an order.
pub(crate) enum Handed {
    /// The engine, which has run no frame.
    Engine(Box<Made>),
    /// There is none, and there would be none the next time. The text is the engine's.
    NoEngine(String),
    /// It panicked while it was made.
    Panicked,
    /// A loader ended while it was at an order for this revision of the program.
    Stalled,
}

#[derive(Debug)]
struct Book {
    asked: Receiver<Asked>,
    /// An order that a loader heard of when it was over already. It comes before those that are asked.
    left: Option<Order>,
    /// The one that the loader is at.
    under_way: Option<Order>,
    /// The revisions of programs that a loader ended with. No loader makes an engine of them any more.
    stalled: Vec<ProgramKey>,
}

impl Default for OrderBook {
    fn default() -> Self {
        let (orders, asked) = channel();
        let book = Book {
            asked,
            left: None,
            under_way: None,
            stalled: Vec::new(),
        };
        Self {
            orders: Orders(orders),
            shared: Arc::new(Shared {
                turn: AtomicU64::new(0),
                book: Mutex::new(book),
            }),
        }
    }
}

impl OrderBook {
    /// Does the orders that are there, on the thread that calls, and waits for no other. It is a loader without a thread
    /// of its own: one that worked before it works no more. The node has a [`Loader`], and a test that steps an instance
    /// itself calls this.
    pub fn work_off(&self) {
        let turn = Turn::begin(self);
        loop {
            match turn.next(Duration::ZERO) {
                Next::Make(program) => turn.make(&program),
                Next::Another => {}
                Next::Nothing | Next::Over => return,
            }
        }
    }

    pub(crate) fn orders(&self) -> Orders {
        self.orders.clone()
    }
}

impl Orders {
    /// Wakes the loader that waits for an order, if one does.
    fn wake(&self) {
        let _ = self.0.send(Asked::Nothing);
    }

    /// Orders an engine of `program`, and does not wait.
    ///
    /// When the book is gone, nothing is ever handed over. That is so once the node stops.
    pub(crate) fn order(&self, program: &Arc<Program>) -> Ticket {
        let (to, handed) = sync_channel(1);
        let open = Arc::new(());
        let order = Order {
            program: Arc::clone(program),
            to,
            ticket: Arc::downgrade(&open),
        };
        let _ = self.0.send(Asked::For(order));
        Ticket {
            handed,
            _open: open,
        }
    }
}

impl Ticket {
    /// What was handed over, if anything was. It does not wait.
    pub(crate) fn look(&self) -> Option<Handed> {
        self.handed.try_recv().ok()
    }
}

impl Order {
    /// Gives back what the instance cannot take, because it is gone or parked.
    fn hand_over(self, handed: Handed) -> Option<Handed> {
        let taken = self.to.try_send(handed);
        taken.err().map(|refused| match refused {
            TrySendError::Full(handed) | TrySendError::Disconnected(handed) => handed,
        })
    }
}

/// The time in which one loader works.
struct Turn {
    shared: Arc<Shared>,
    number: u64,
}

/// What there is for a loader to do.
enum Next {
    /// To make an engine of this program. The order is marked.
    Make(Arc<Program>),
    /// To ask again. An order is done with.
    Another,
    /// Nothing, for now.
    Nothing,
    /// Another loader works.
    Over,
}

impl Turn {
    /// Begins one, and ends that of the loader before it. The order that was under way is done with.
    fn begin(book: &OrderBook) -> Self {
        let shared = Arc::clone(&book.shared);
        let number = shared.turn.fetch_add(1, Ordering::AcqRel) + 1;
        // One that waits for an order has the book open. It would go on doing so.
        book.orders.wake();
        let mut open = shared.open();
        if let Some(order) = open.under_way.take() {
            open.stalled.push(order.program.key);
            order.hand_over(Handed::Stalled);
        }
        drop(open);
        Self { shared, number }
    }

    /// Whether another loader has begun since.
    fn is_over(&self) -> bool {
        self.shared.turn.load(Ordering::Acquire) != self.number
    }

    /// The book, or `None` when another loader has begun since. It does not wait for that one, which may have the book
    /// open for as long as there is no order.
    fn open(&self) -> Option<MutexGuard<'_, Book>> {
        if self.is_over() {
            return None;
        }
        let book = self.shared.open();
        (!self.is_over()).then_some(book)
    }

    /// Takes the next order, and waits for one for this long.
    fn next(&self, wait: Duration) -> Next {
        let Some(mut book) = self.open() else {
            return Next::Over;
        };
        match book.hear(wait) {
            Some(Asked::For(order)) => self.take(&mut book, order),
            Some(Asked::Nothing) => Next::Another,
            None => Next::Nothing,
        }
    }

    /// Takes this order, and marks it when there is an engine to make for it.
    fn take(&self, book: &mut Book, order: Order) -> Next {
        // Another may have begun during the wait. It would find the mark, and take a good program for one that hangs.
        if self.is_over() {
            book.left = Some(order);
            return Next::Over;
        }
        if order.ticket.strong_count() == 0 {
            return Next::Another;
        }
        if book.stalled.contains(&order.program.key) {
            order.hand_over(Handed::Stalled);
            return Next::Another;
        }
        let program = Arc::clone(&order.program);
        book.under_way = Some(order);
        Next::Make(program)
    }

    /// Makes an engine for the order that is under way, and hands it over.
    fn make(&self, program: &Program) {
        let handed = match contain(|| program.make()) {
            Ok(Ok(made)) => Handed::Engine(Box::new(made)),
            Ok(Err(why)) => Handed::NoEngine(why.to_string()),
            Err(_) => Handed::Panicked,
        };
        // The instance that a panic here would count for is gone, and the engine with it.
        let _ = drop_inside(self.hand_over(handed));
    }

    /// Gives back what nobody takes.
    fn hand_over(&self, handed: Handed) -> Option<Handed> {
        // When another has begun, the order is done with.
        let order = self.open().and_then(|mut book| book.under_way.take());
        match order {
            Some(order) => order.hand_over(handed),
            None => Some(handed),
        }
    }
}

impl Book {
    /// What there is next, and waits for it for this long. The one that was left is the first.
    fn hear(&mut self, wait: Duration) -> Option<Asked> {
        if let Some(order) = self.left.take() {
            return Some(Asked::For(order));
        }
        if wait.is_zero() {
            self.asked.try_recv().ok()
        } else {
            self.asked.recv_timeout(wait).ok()
        }
    }
}

impl Shared {
    fn open(&self) -> MutexGuard<'_, Book> {
        // What a loader that panicked left in it is whole, because no two things in it change together.
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The thread that does the orders of an [`OrderBook`].
///
/// Dropping this tells the thread to stop and does not wait for it.
#[derive(Debug)]
pub struct Loader {
    running: JoinHandle<()>,
    ends: Ends,
}

/// Tells the thread to stop when it is dropped.
#[derive(Debug)]
struct Ends {
    stops: Arc<AtomicBool>,
    wakes: Orders,
}

impl Drop for Ends {
    fn drop(&mut self) {
        self.stops.store(true, Ordering::Release);
        self.wakes.wake();
    }
}

impl Loader {
    /// Starts one on the orders of `book`. One that was started on it before does no other order from now on, and what it
    /// is at is not done again ([module](self), "A loader that ends"). Nobody else marks `heartbeat`.
    ///
    /// # Errors
    ///
    /// When the operating system cannot start the thread. The one before it works no more then either.
    pub fn start(book: &OrderBook, heartbeat: Heartbeat) -> io::Result<Self> {
        let ends = Ends {
            stops: Arc::default(),
            wakes: book.orders(),
        };
        let (turn, stops) = (Turn::begin(book), Arc::clone(&ends.stops));
        let work = move || {
            loop {
                heartbeat.mark();
                if stops.load(Ordering::Acquire) {
                    return;
                }
                match turn.next(LONGEST_WAIT) {
                    Next::Make(program) => turn.make(&program),
                    Next::Another | Next::Nothing => {}
                    Next::Over => return,
                }
            }
        };
        let running = thread::Builder::new()
            .name("kelva-loader".to_owned())
            .spawn(work)?;
        Ok(Self { running, ends })
    }

    /// Whether the thread has ended. Before [`stop`](Self::stop) was called, and while no other loader was started, that
    /// means that it died.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.running.is_finished()
    }

    /// Stops the thread and waits for it. It takes no other order. The one that it is at it does first, and nobody knows
    /// how long that takes, so whoever has to go on does not wait for this without an end.
    ///
    /// # Errors
    ///
    /// [`LoaderDied`] when it had died of a panic.
    pub fn stop(self) -> Result<(), LoaderDied> {
        let Self { running, ends } = self;
        drop(ends);
        running.join().map_err(|carried| {
            let_go(carried);
            LoaderDied
        })
    }
}

/// The loader died of a panic that was not the engine's. The orders that were left are still in the book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoaderDied;

impl std::fmt::Display for LoaderDied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the loader died of a panic")
    }
}

impl std::error::Error for LoaderDied {}

#[cfg(test)]
mod tests;
