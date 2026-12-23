//! What a loader does with its orders, and what becomes of them when it ends. The threads here are real. No test decides
//! by how fast one of them is: it waits for what has to come, and what must not come is looked for once everything else
//! is done.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::panic::panic_any;
use std::time::Instant;

use kelva_base::supervision::Pulse;

use super::*;
use crate::tests::faults::{DiesAgain, Hanging, Place};
use crate::tests::made_up_rule::{Table, graph, load};

/// Long enough for a thread that does its work, however busy the machine is.
const PATIENCE: Duration = Duration::from_secs(30);

fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !is_so() {
        assert!(Instant::now() < end, "it never came to that: {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

/// The made-up rule's program. A new one each time, so that each has faults of its own. It is the same revision.
fn program() -> Arc<Program> {
    Table::new().bound().program
}

/// The same with another limit, which is another revision.
fn another_revision() -> Arc<Program> {
    use crate::tests::made_up_rule::{CARD, DESCRIPTIONS, VECTORS};
    let graph = graph().to_string().replace("0.1", "0.2");
    let graph = serde_json::from_str(&graph).unwrap();
    let card = CARD.replace("0.1", "0.2");
    let rule = load(&graph, VECTORS, &card, DESCRIPTIONS).unwrap();
    Arc::clone(rule.program())
}

fn start(book: &OrderBook) -> Loader {
    Loader::start(book, Heartbeat::default()).unwrap()
}

/// What comes of an order, in one word.
fn word(handed: &Handed) -> &'static str {
    match handed {
        Handed::Engine(_) => "engine",
        Handed::NoEngine(_) => "none",
        Handed::Panicked => "panicked",
        Handed::Stalled => "stalled",
    }
}

/// Waits for what comes of this order.
fn comes(ticket: &Ticket) -> &'static str {
    word(&ticket.handed.recv_timeout(PATIENCE).unwrap())
}

/// A loader at an order that does not get done, until the test lets go.
struct Stuck {
    /// A test that fails drops the fields in this order. The thread has to be let go first: were the queue of the orders
    /// full, dropping the loader would wait for it.
    hangs: Hanging,
    book: OrderBook,
    loader: Loader,
    ticket: Ticket,
    program: Arc<Program>,
}

fn stuck() -> Stuck {
    let book = OrderBook::default();
    let program = program();
    let hangs = program.faults.hang();
    let ticket = book.orders().order(&program);
    let loader = start(&book);
    hangs.until_it_hangs();
    Stuck {
        hangs,
        book,
        loader,
        ticket,
        program,
    }
}

#[test]
fn each_order_is_done_whether_it_came_before_the_loader_or_after_it() {
    let book = OrderBook::default();
    let before = [program(), another_revision()].map(|it| book.orders().order(&it));
    let loader = start(&book);
    assert_eq!(before.each_ref().map(comes), ["engine"; 2]);
    let after = book.orders().order(&program());
    assert_eq!(comes(&after), "engine");
    assert!(!loader.has_ended());
    assert_eq!(loader.stop(), Ok(()));
}

#[test]
fn a_program_that_panics_or_gives_no_engine_holds_up_no_other() {
    let book = OrderBook::default();
    let [panics, refuses, good] = [program(), program(), program()];
    panics.faults.panic_at(&[Place::Make]);
    refuses.faults.refuse_engines(1);
    let orders = [&panics, &refuses, &good].map(|it| book.orders().order(it));
    let loader = start(&book);
    let came = orders.each_ref().map(comes);
    assert_eq!(came, ["panicked", "none", "engine"]);
    // A panic was caught, so the thread did not end, and the program may be ordered again.
    assert_eq!(comes(&book.orders().order(&panics)), "engine");
    assert_eq!(loader.stop(), Ok(()));
}

#[test]
fn a_loader_that_starts_beside_one_that_hangs_leaves_that_program_out_and_makes_the_others() {
    let first = stuck();
    let (book, ticket, hanging) = (first.book, first.ticket, first.program);
    let orders = book.orders();
    // They wait behind it: the same revision for another instance, and another program.
    let (same, other) = (orders.order(&program()), orders.order(&another_revision()));
    assert!(ticket.look().is_none() && same.look().is_none() && other.look().is_none());

    let second = start(&book);
    assert_eq!(
        [&ticket, &same, &other].map(comes),
        ["stalled", "stalled", "engine"]
    );
    // One that asks for it later is an instance of it that ran and panicked.
    let (later, good) = (orders.order(&hanging), orders.order(&another_revision()));
    assert_eq!([&later, &good].map(comes), ["stalled", "engine"]);

    // What the first one hands over late is dropped, and it does nothing more.
    hanging.faults.panic_at(&[Place::Drop]);
    let next = orders.order(&another_revision());
    drop(first.hangs);
    wait_until("the first one ends", || first.loader.has_ended());
    assert_eq!(hanging.faults.panics_left(), 0);
    assert!(ticket.look().is_none() && later.look().is_none());
    assert_eq!(comes(&next), "engine");
    // Its own end was in order, and the second one works on.
    assert_eq!((first.loader.stop(), second.has_ended()), (Ok(()), false));
    assert_eq!(second.stop(), Ok(()));
}

/// The first one ended in the middle of an order, as after a panic of its own that nobody caught.
#[test]
fn an_order_that_was_under_way_is_not_taken_again_whatever_ended_the_loader_and_the_rest_are() {
    let book = OrderBook::default();
    let (at, waits) = (program(), another_revision());
    let tickets = [&at, &waits].map(|it| book.orders().order(it));
    let turn = Turn::begin(&book);
    assert!(matches!(turn.next(Duration::ZERO), Next::Make(_)));
    drop(turn);

    at.faults.panic_at(&[Place::Make]);
    let loader = start(&book);
    assert_eq!(tickets.each_ref().map(comes), ["stalled", "engine"]);
    assert_eq!(at.faults.panics_left(), 1);
    assert_eq!(loader.stop(), Ok(()));
}

#[test]
fn the_orders_that_a_loader_left_are_done_by_the_next_one() {
    let book = OrderBook::default();
    let first = start(&book);
    assert_eq!(comes(&book.orders().order(&program())), "engine");
    assert_eq!(first.stop(), Ok(()));
    let left = [program(), program()].map(|it| book.orders().order(&it));
    assert!(left.iter().all(|it| it.look().is_none()));
    let second = start(&book);
    assert_eq!(left.each_ref().map(comes), ["engine"; 2]);
    assert_eq!(second.stop(), Ok(()));
}

/// Neither of the two holds the other up, though both wait for the same orders.
#[test]
fn a_loader_that_waits_for_an_order_makes_way_for_one_that_starts() {
    let book = OrderBook::default();
    let first = start(&book);
    assert_eq!(comes(&book.orders().order(&program())), "engine");
    let second = start(&book);
    wait_until("the first one ends", || first.has_ended());
    assert_eq!(comes(&book.orders().order(&program())), "engine");
    assert_eq!((first.stop(), second.stop()), (Ok(()), Ok(())));
}

/// The turn is raised here by hand, at the moment between the end of the wait and the mark.
#[test]
fn an_order_that_a_loader_hears_of_after_its_turn_is_the_first_one_of_the_next_and_condemns_no_program()
 {
    let book = OrderBook::default();
    let (heard, behind) = (program(), another_revision());
    let first = Turn::begin(&book);
    let ticket = book.orders().order(&heard);
    let mut open = first.open().unwrap();
    // The beginning of a turn wakes whoever waits, so that is the first thing that it hears.
    assert!(matches!(open.hear(Duration::ZERO), Some(Asked::Nothing)));
    let Some(Asked::For(order)) = open.hear(Duration::ZERO) else {
        panic!("it is an order");
    };
    book.shared.turn.fetch_add(1, Ordering::AcqRel);
    assert!(matches!(first.take(&mut open, order), Next::Over));
    drop(open);

    // The one behind it hangs, so the first can only be done before it.
    let hangs = behind.faults.hang();
    let waits = book.orders().order(&behind);
    let next = start(&book);
    assert_eq!(comes(&ticket), "engine");
    hangs.until_it_hangs();
    drop(hangs);
    assert_eq!(comes(&waits), "engine");
    assert_eq!(next.stop(), Ok(()));
}

/// The loader hangs, so nobody takes one of them.
#[test]
fn hundreds_of_orders_wait_beside_a_loader_that_hangs_and_none_of_those_who_order_does() {
    let it = stuck();
    let orders = it.book.orders();
    let program = another_revision();
    let ordering = thread::spawn(move || {
        let tickets = (0..500).map(|_| orders.order(&program));
        tickets.collect::<Vec<_>>()
    });
    wait_until("they have ordered", || ordering.is_finished());
    let tickets = ordering.join().unwrap();
    assert!(tickets.iter().all(|it| it.look().is_none()));
    drop(it.hangs);
    assert!(tickets.iter().all(|it| comes(it) == "engine"));
    assert_eq!(it.loader.stop(), Ok(()));
}

#[test]
fn an_order_of_which_nobody_has_the_ticket_is_not_done() {
    let book = OrderBook::default();
    let (gone, wanted) = (program(), program());
    gone.faults.panic_at(&[Place::Make]);
    drop(book.orders().order(&gone));
    let ticket = book.orders().order(&wanted);
    book.work_off();
    assert_eq!(ticket.look().as_ref().map(word), Some("engine"));
    assert_eq!(gone.faults.panics_left(), 1);
}

/// The instance goes away while its engine is made. The panic of the engine's drop comes out nowhere.
#[test]
fn an_engine_that_nobody_takes_any_more_is_dropped_and_the_loader_goes_on() {
    let it = stuck();
    drop(it.ticket);
    it.program.faults.panic_at(&[Place::Drop]);
    drop(it.hangs);
    assert_eq!(comes(&it.book.orders().order(&program())), "engine");
    assert_eq!(it.program.faults.panics_left(), 0);
    assert_eq!(it.loader.stop(), Ok(()));
}

#[test]
fn a_stop_wakes_a_loader_that_waits_and_waits_for_one_that_makes_an_engine() {
    let idle = start(&OrderBook::default());
    assert_eq!(idle.stop(), Ok(()));

    let it = stuck();
    let waits = it.book.orders().order(&program());
    let stops = Arc::clone(&it.loader.ends.stops);
    let stopping = thread::spawn(move || it.loader.stop());
    wait_until("it is told", || stops.load(Ordering::Acquire));
    assert!(!stopping.is_finished());
    drop(it.hangs);
    assert_eq!(stopping.join().unwrap(), Ok(()));
    // The order that it was at is done, and it took no other.
    assert_eq!(comes(&it.ticket), "engine");
    assert!(waits.look().is_none());
}

/// No panic of an engine gets that far, so the thread here is another one.
#[test]
fn whoever_stops_a_loader_that_died_is_told_so_though_dropping_what_it_died_of_panics() {
    let ends = Ends {
        stops: Arc::default(),
        wakes: OrderBook::default().orders(),
    };
    let running = thread::spawn(|| panic_any(DiesAgain));
    assert_eq!(Loader { running, ends }.stop(), Err(LoaderDied));
}

#[test]
fn a_loader_that_is_dropped_ends_by_itself() {
    let book = OrderBook::default();
    let loader = start(&book);
    assert_eq!(comes(&book.orders().order(&program())), "engine");
    let held = Arc::downgrade(&book.shared);
    drop((loader, book));
    // The thread has the last hold of the book.
    wait_until("the thread ends", || held.strong_count() == 0);
}

#[test]
fn a_loader_marks_between_orders_and_while_it_has_none_and_not_while_it_is_at_one() {
    let heartbeat = Heartbeat::default();
    let mut pulse: Pulse = heartbeat.pulse();
    let mut has_marked = || pulse.look(Duration::from_secs(1)).is_zero();
    let book = OrderBook::default();
    let loader = Loader::start(&book, heartbeat).unwrap();
    // It has nothing to do. Its second mark comes after a wait.
    for _ in 0..2 {
        wait_until("it marks", &mut has_marked);
    }
    let hanging = program();
    let hangs = hanging.faults.hang();
    let orders = [&hanging, &program()].map(|it| book.orders().order(it));
    hangs.until_it_hangs();
    has_marked();
    assert!(!has_marked());
    drop(hangs);
    assert_eq!(orders.each_ref().map(comes), ["engine"; 2]);
    wait_until("it marks again", &mut has_marked);
    assert_eq!(loader.stop(), Ok(()));
}
