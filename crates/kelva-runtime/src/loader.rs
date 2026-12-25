//! The thread that makes engines, so that neither a scan thread nor the start of the node waits for one.
//!
//! An instance [starts](crate::instance::Instance::start) without an engine and orders one in an [`OrderBook`]. After a
//! panic it orders another. The [`Loader`] takes one order after the other and hands each engine over, and the instance
//! finds it in its next frame. An instance has one order open at most, so there are never more than there are instances.
//!
//! The first order of an instance can come with the state that the stop before had stored. The engine then gets that. It is
//! gone from the order with that, whatever comes of it, and no other order has one: so an instance has one such engine in a
//! start of the node at most, and it is its first. When the engine does not take the state, or panics over it, the loader
//! tries a fresh one in the same turn. The instance gets the reason with whatever comes of that, and logs it.
//!
//! The engines that a scan thread makes itself are those of a rule that starts fresh: one in the frame that finds a gap,
//! and another in the next one after a late frame ([`crate::instance`], "Runs"). It makes none of a program that hung a
//! loader.
//!
//! # Nobody waits for a loader
//!
//! An instance puts its order into a queue of the standard library that takes any number, and looks for its engine
//! without waiting. The book has a lock, and only loaders take it. None holds it while it makes an engine, and one that
//! waits for an order lets go of it when another starts.
//!
//! # A loader that ends or is given up
//!
//! The book outlives it, so another one goes on with the orders that are left. The supervisor of the node starts it, after
//! a wait. Before that, as soon as it finds that the loader has ended or hangs, it [ends its turn](OrderBook::end_turn).
//! When the loader was at an order then, that revision of the program is marked. It hung one loader, or ended it, so it
//! would do the same to the next one, and to a scan thread too. When the order had a state, it can be the state that did it,
//! and nobody can tell the two apart from outside. The program is marked all the same: were it not, a bad program could hang
//! two loaders, and the second one parks the loader for every rule. The state is not tried again either.
//!
//! No engine of a marked program is ever made again, by a loader or on a scan thread. Each instance of it goes on for as
//! long as it needs no other engine, and is [parked](Parked::EngineBuildStalled) in the frame that needs one. An instance
//! has the mark since its start and reads it as a flag. So it learns of it in its next frame, also when no other loader ever
//! starts. The mark holds until the node starts again.
//!
//! One loader works at a time, and it is the last one whose turn began. What an earlier one still makes is dropped, and it
//! ends when it is done with that. An order that an earlier one hears of only then stays in the book, as the first that
//! the next one takes.
//!
//! A loader [begins](Loader::begin) only when whoever started it says so. One that is started too late, after its turn, is
//! dropped and was never at an order.
//!
//! An order comes with its program read and checked, and with its state, so the loader is at the program from the moment
//! that it takes the order. Whatever a loader reads for an order one day, it has to read before that. Otherwise a slow disk
//! would park a good rule.
//!
//! # A panic
//!
//! One while a fresh engine is made is caught. The instance is told, and counts it as its own. One over a state is caught
//! too. It is a refusal of that state, and counts for nobody. Any other ends the loader, and nobody else: its [`Thread`]
//! lets go of what the panic carried.
//!
//! # A loader that hangs
//!
//! It marks its [`Heartbeat`] between two orders, and once a second while it has none.

mod turns;

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use kelva_base::supervision::{Died, Heartbeat, Thread};

use self::turns::{Mark, Number, Turns};
use crate::boundary::{contain, drop_inside};
#[cfg(doc)]
use crate::frame::Parked;
use crate::rule::{Made, Program};
use crate::snapshot::{Checked, Refusal};

/// The longest wait for an order, after which a loader marks its heartbeat again.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// The orders for engines. A clone is the same book. The [`Loader`]s work from it, and instances order in it.
#[derive(Clone, Debug)]
pub struct OrderBook {
    queue: Queue,
    shared: Arc<Shared>,
}

/// What the loaders of a book share.
#[derive(Debug)]
struct Shared {
    /// It is no part of the book, so that one that waits for an order with the book open sees that its turn is over.
    turns: Turns,
    /// Only a loader locks it. It holds the lock while it waits for an order, and never while it makes an engine.
    book: Mutex<Book>,
}

/// The end of the book where the orders are put in. It does not keep the book.
#[derive(Clone, Debug)]
struct Queue(Sender<Asked>);

/// Where the instances of one revision of a program order.
pub(crate) struct Orders {
    queue: Queue,
    program: Arc<Program>,
    mark: Mark,
}

#[derive(Debug)]
enum Asked {
    For(Order),
    /// For nothing. It wakes a loader that waits.
    Nothing,
}

/// An order for an engine.
///
/// It is gone when something was handed over, when its instance is gone or parked, or when its program is marked.
#[derive(Debug)]
struct Order {
    program: Arc<Program>,
    /// The state that the engine is to go on from. The engine is a fresh one when there is none.
    state: Option<Checked>,
    mark: Mark,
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
    /// This came of the fresh engine that was ordered.
    Fresh(Fresh),
    /// The engine with the state that came with the order. It has run no frame since.
    Restored(Box<Made>),
    /// The engine did not take that state, for this reason. This came of the fresh one that was tried in its place.
    InsteadOfRestored(Refusal, Fresh),
}

/// What came of the try to make a fresh engine.
pub(crate) enum Fresh {
    /// The engine, which has run no frame.
    Engine(Box<Made>),
    /// There is none, and there would be none the next time. The text is the engine's.
    NoEngine(String),
    /// It panicked while it was made.
    Panicked,
}

#[derive(Debug)]
struct Book {
    asked: Receiver<Asked>,
    /// An order that a loader heard of when its turn was over already. It comes before those that are asked.
    left: Option<Order>,
}

impl Default for OrderBook {
    fn default() -> Self {
        let (queue, asked) = channel();
        Self {
            queue: Queue(queue),
            shared: Arc::new(Shared {
                turns: Turns::default(),
                book: Mutex::new(Book { asked, left: None }),
            }),
        }
    }
}

impl OrderBook {
    /// Does the orders that are there, on the thread that calls, and waits for no other. It is a loader without a thread
    /// of its own: one that worked before it works no more. The node has a [`Loader`], and a test that steps an instance
    /// itself calls this.
    pub fn work_off(&self) {
        let turn = self.next_turn();
        loop {
            match turn.next(Duration::ZERO) {
                Next::Make(order) => turn.make(order),
                Next::Another => {}
                Next::Nothing | Next::Over => return,
            }
        }
    }

    /// Ends the turn of the loader that works, because it has ended or is given up. It does no order from now on. When it
    /// was at one, no engine of that program is made any more ([module](self), "A loader that ends or is given up").
    ///
    /// It takes no lock and waits for nobody, whatever the loader is at.
    pub fn end_turn(&self) {
        self.shared.turns.end();
    }

    /// Begins the turn of another loader, and [ends](Self::end_turn) the one before it. It waits for nobody.
    #[must_use]
    pub fn next_turn(&self) -> Turn {
        Turn {
            number: self.shared.turns.end(),
            book: self.clone(),
        }
    }

    /// Where the instances of `program` order. It looks for the mark of the program, so an instance asks once.
    pub(crate) fn orders(&self, program: &Arc<Program>) -> Orders {
        Orders {
            queue: self.queue.clone(),
            mark: self.shared.turns.mark(program.key),
            program: Arc::clone(program),
        }
    }
}

#[cfg(test)]
impl OrderBook {
    /// Has a loader come to the next order and hang there, and gives it up. The program of the order is marked.
    pub(crate) fn hang_a_loader(&self) {
        let turn = self.next_turn();
        loop {
            match turn.next(Duration::ZERO) {
                Next::Make(_) => return self.end_turn(),
                Next::Another => {}
                Next::Nothing | Next::Over => panic!("there is no order to hang at"),
            }
        }
    }

    /// Takes every order out, and gives how many there were.
    pub(crate) fn take_the_orders(&self) -> usize {
        let mut book = self.shared.open();
        let all = std::iter::from_fn(|| book.hear(Duration::ZERO));
        all.filter(|asked| matches!(asked, Asked::For(_))).count()
    }
}

impl Queue {
    /// Wakes the loader that waits for an order, if one does.
    fn wake(&self) {
        let _ = self.0.send(Asked::Nothing);
    }
}

impl Orders {
    /// Orders a fresh engine, and does not wait.
    ///
    /// When the book is gone, nothing is ever handed over. That is so once the node stops. Nothing is either when the
    /// program [is marked](Self::is_marked), now or later.
    pub(crate) fn order(&self) -> Ticket {
        self.order_with(None)
    }

    /// The same for an engine that goes on from `state`, when there is one.
    pub(crate) fn order_with(&self, state: Option<Checked>) -> Ticket {
        let (to, handed) = sync_channel(1);
        let open = Arc::new(());
        let order = Order {
            program: Arc::clone(&self.program),
            state,
            mark: self.mark.clone(),
            to,
            ticket: Arc::downgrade(&open),
        };
        let _ = self.queue.0.send(Asked::For(order));
        Ticket {
            handed,
            _open: open,
        }
    }

    /// Whether the program has hung a loader, or ended one, so that nobody may make an engine of it. It reads one flag.
    pub(crate) fn is_marked(&self) -> bool {
        self.mark.is_set()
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

/// The time in which one loader works. The [next](OrderBook::next_turn) one ends it.
#[derive(Debug)]
pub struct Turn {
    number: Number,
    book: OrderBook,
}

/// What there is for a loader to do.
enum Next {
    /// To make an engine for this order. The loader is at its program.
    Make(Order),
    /// To ask again. An order is done with.
    Another,
    /// Nothing, for now.
    Nothing,
    /// The turn is over.
    Over,
}

impl Turn {
    /// Whether it has ended.
    fn is_over(&self) -> bool {
        self.turns().is_over(self.number)
    }

    fn turns(&self) -> &Turns {
        &self.book.shared.turns
    }

    /// The book, or `None` when the turn is over. It does not wait for the loader of a later one, which may have the book
    /// open for as long as there is no order.
    fn open(&self) -> Option<MutexGuard<'_, Book>> {
        if self.is_over() {
            return None;
        }
        let book = self.book.shared.open();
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

    /// Takes this order, when there is an engine to make for it.
    fn take(&self, book: &mut Book, order: Order) -> Next {
        // The instance of a marked program sees the mark by itself.
        if order.ticket.strong_count() == 0 || order.mark.is_set() {
            return Next::Another;
        }
        // The turn may have ended during the wait, and nobody may take a good program for one that hangs.
        if !self.turns().takes(self.number, &order.mark) {
            book.left = Some(order);
            return Next::Over;
        }
        Next::Make(order)
    }

    /// Makes an engine for the order that the loader is at, and hands it over.
    fn make(&self, mut order: Order) {
        let handed = match order.state.take().map(|state| order.program.restore(state)) {
            None => Handed::Fresh(fresh(&order.program)),
            Some(Ok(made)) => Handed::Restored(Box::new(made)),
            Some(Err(why)) => Handed::InsteadOfRestored(why, fresh(&order.program)),
        };
        let is_done = self.turns().is_done(self.number, &order.mark);
        let left = if is_done {
            order.hand_over(handed)
        } else {
            Some(handed)
        };
        // The instance that a panic here would count for is gone, and the engine with it.
        let _ = drop_inside(left);
    }

    /// Starts the thread of the loader of this turn. It does nothing before it is told to [begin](Loader::begin). Nobody
    /// else marks `heartbeat`.
    ///
    /// # Errors
    ///
    /// When the operating system cannot start the thread. The loader of the turn before works no more then either.
    pub fn start(self, heartbeat: Heartbeat) -> io::Result<Loader> {
        // One that waits for an order has the book open. It would go on doing so.
        self.book.queue.wake();
        let ends = Ends {
            stops: Arc::default(),
            wakes: self.book.queue.clone(),
        };
        let stops = Arc::clone(&ends.stops);
        let (begins, may_begin) = channel();
        let work = move || {
            if may_begin.recv().is_err() {
                return;
            }
            loop {
                heartbeat.mark();
                if stops.load(Ordering::Acquire) {
                    return;
                }
                match self.next(LONGEST_WAIT) {
                    Next::Make(order) => self.make(order),
                    Next::Another | Next::Nothing => {}
                    Next::Over => return,
                }
            }
        };
        let running = Thread::spawn("kelva-loader", work)?;
        Ok(Loader {
            running,
            begins,
            ends,
        })
    }
}

/// Tries to make a fresh engine of `program`.
fn fresh(program: &Program) -> Fresh {
    match contain(|| program.make()) {
        Ok(Ok(made)) => Fresh::Engine(Box::new(made)),
        Ok(Err(why)) => Fresh::NoEngine(why.to_string()),
        Err(_) => Fresh::Panicked,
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
/// Dropping this tells the thread to stop and does not wait for it. It may have died, or die later: it is a [`Thread`].
#[derive(Debug)]
pub struct Loader {
    running: Thread,
    /// The thread waits for one word of it. When this is gone before that, it ends.
    begins: Sender<()>,
    ends: Ends,
}

/// Tells the thread to stop when it is dropped.
#[derive(Debug)]
struct Ends {
    stops: Arc<AtomicBool>,
    wakes: Queue,
}

impl Drop for Ends {
    fn drop(&mut self) {
        self.stops.store(true, Ordering::Release);
        self.wakes.wake();
    }
}

impl Loader {
    /// Starts one on the orders of `book`, in the [next turn](OrderBook::next_turn), and has it [begin](Self::begin) at
    /// once.
    ///
    /// # Errors
    ///
    /// Those of [`Turn::start`].
    pub fn start(book: &OrderBook, heartbeat: Heartbeat) -> io::Result<Self> {
        let loader = book.next_turn().start(heartbeat)?;
        loader.begin();
        Ok(loader)
    }

    /// Lets the thread begin. It waits for nothing.
    pub fn begin(&self) {
        // One that is gone is seen as one that has ended.
        let _ = self.begins.send(());
    }

    /// Whether the thread has ended. Before [`stop`](Self::stop) was called, and while its turn goes on, that means that it
    /// died.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.running.has_ended()
    }

    /// Stops the thread and waits for it. It takes no other order. The one that it is at it does first, and nobody knows
    /// how long that takes, so whoever has to go on does not wait for this without an end.
    ///
    /// # Errors
    ///
    /// [`LoaderDied`] when it had died of a panic.
    pub fn stop(self) -> Result<(), LoaderDied> {
        let Self {
            running,
            begins,
            ends,
        } = self;
        drop((begins, ends));
        running.join().map_err(|Died| LoaderDied)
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
