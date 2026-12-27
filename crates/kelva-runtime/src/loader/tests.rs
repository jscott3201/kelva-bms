//! What a loader does with its orders, and what becomes of them when it ends. The threads here are real. No test decides
//! by how fast one of them is: it waits for what has to come, and what must not come is looked for once everything else
//! is done.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::panic::panic_any;
use std::thread;
use std::time::Instant;

use kelva_base::supervision::Pulse;

use super::*;
use crate::rule::Footprint;
use crate::snapshot::tests as snapshots;
use crate::tests::faults::{DiesAgain, Hanging, Place};
use crate::tests::made_up_rule::{self, Table};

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

/// That of another revision.
fn another_revision() -> Arc<Program> {
    Arc::clone(made_up_rule::another_revision().program())
}

fn start(book: &OrderBook) -> Loader {
    Loader::start(book, Heartbeat::default()).unwrap()
}

/// What comes of an order, in one word.
fn word(handed: &Handed) -> &'static str {
    match handed {
        Handed::Fresh(Fresh::Engine(_)) => "engine",
        Handed::Fresh(Fresh::NoEngine(_)) => "none",
        Handed::Fresh(Fresh::Panicked) => "panicked",
        Handed::Restored(_) => "restored",
        Handed::InsteadOfRestored(_, Fresh::Engine(_)) => "instead",
        Handed::InsteadOfRestored(_, Fresh::NoEngine(_)) => "none instead",
        Handed::InsteadOfRestored(_, Fresh::Panicked) => "panicked instead",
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
    let ticket = book.orders(&program).order();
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
    let before = [program(), another_revision()].map(|it| book.orders(&it).order());
    let loader = start(&book);
    assert_eq!(before.each_ref().map(comes), ["engine"; 2]);
    let after = book.orders(&program()).order();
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
    let orders = [&panics, &refuses, &good].map(|it| book.orders(it).order());
    let loader = start(&book);
    let came = orders.each_ref().map(comes);
    assert_eq!(came, ["panicked", "none", "engine"]);
    // A panic was caught, so the thread did not end, and the program may be ordered again.
    assert_eq!(comes(&book.orders(&panics).order()), "engine");
    assert_eq!(loader.stop(), Ok(()));
}

/// The state of a stop after this frame of the made-up program, a minute into its run.
fn state_after_a_minute() -> Vec<u8> {
    let Made { mut engine, slots } = program().make().unwrap();
    let x = [oce_api::Value::Real(2.0)];
    engine.execute_slots(&slots, 60.0, &x).unwrap();
    engine.state_snapshot().unwrap().into_bytes()
}

/// The same as the start after that stop has it, with these bytes.
fn stored(state: &[u8]) -> Checked {
    let snapshot = snapshots::written_by(7, &snapshots::name(1), state);
    let passed = snapshot.passes(&snapshots::name(1), &snapshots::start(8));
    passed.unwrap()
}

fn last_frame(made: &Made) -> Option<f64> {
    made.engine.last_frame_time()
}

#[test]
fn an_order_with_a_state_brings_the_engine_that_has_run_that_far_and_one_without_a_fresh_one() {
    let (book, program) = (OrderBook::default(), program());
    let orders = book.orders(&program);
    let state = stored(&state_after_a_minute());
    let [with, without] = [Some(state), None].map(|state| orders.order_with(state));
    book.work_off();
    let Some(Handed::Restored(made)) = with.look() else {
        panic!("it has no engine with the state");
    };
    assert_eq!(last_frame(&made), Some(60.0));
    let Some(Handed::Fresh(Fresh::Engine(made))) = without.look() else {
        panic!("it has no fresh engine");
    };
    assert_eq!(last_frame(&made), None);
}

/// Each panic is caught, so neither the loader ends nor is the program marked.
#[test]
fn a_state_that_no_engine_takes_is_told_with_a_fresh_engine_in_the_same_turn() {
    let good = state_after_a_minute();
    for (state, panics) in [
        (&b"no state"[..], None),
        (&good, Some(Place::Restore)),
        (&good, Some(Place::Make)),
    ] {
        let (book, program) = (OrderBook::default(), program());
        program.faults.panic_at(panics.as_slice());
        let orders = book.orders(&program);
        let ticket = orders.order_with(Some(stored(state)));
        book.work_off();
        let Some(Handed::InsteadOfRestored(why, Fresh::Engine(made))) = ticket.look() else {
            panic!("{panics:?}: nobody says that the state was refused");
        };
        assert_eq!(why.code(), "refused_by_engine", "{panics:?}");
        assert_eq!(last_frame(&made), None, "{panics:?}");
        assert_eq!(program.faults.panics_left(), 0);
        assert!(!orders.is_marked());
    }
}

/// What is wrong with the program itself is told as it is without a state, and beside why the state was refused.
#[test]
fn a_program_that_gives_no_fresh_engine_either_says_both() {
    let (book, [panics, refuses]) = (OrderBook::default(), [program(), program()]);
    panics.faults.panic_at(&[Place::Make; 2]);
    refuses.faults.refuse_engines(2);
    let state = state_after_a_minute();
    let orders = [&panics, &refuses].map(|it| book.orders(it).order_with(Some(stored(&state))));
    let loader = start(&book);
    assert_eq!(
        orders.each_ref().map(comes),
        ["panicked instead", "none instead"]
    );
    assert_eq!(loader.stop(), Ok(()));
}

#[test]
fn a_state_waits_with_its_order_for_the_loader_after_the_one_that_was_given_up() {
    let first = stuck();
    let state = stored(&state_after_a_minute());
    let waits = first
        .book
        .orders(&another_revision())
        .order_with(Some(state));
    first.book.end_turn();
    let second = start(&first.book);
    // An engine of another revision has other blocks, and would not take it.
    assert_eq!(comes(&waits), "instead");
    assert_eq!(second.stop(), Ok(()));
}

/// It can be the state that hangs it, or the program. Nobody can tell that from outside.
#[test]
fn a_program_whose_state_hangs_the_loader_is_marked_and_the_state_is_not_tried_again() {
    let (book, program) = (OrderBook::default(), program());
    let first = book.next_turn().start(Heartbeat::default()).unwrap();
    let hangs = program.faults.stop_at(Place::Restore);
    let orders = book.orders(&program);
    let ticket = orders.order_with(Some(stored(&state_after_a_minute())));
    let of_another_instance = orders.order();
    first.begin();
    hangs.wait();
    book.end_turn();
    assert!(orders.is_marked());
    let second = start(&book);
    // It is past the order by then.
    assert_eq!(comes(&book.orders(&another_revision()).order()), "engine");
    drop(hangs);
    wait_until("the first one ends", || first.has_ended());
    assert!(ticket.look().is_none() && of_another_instance.look().is_none());
    // The one that the state went into, and no other.
    assert_eq!(program.faults.makers().len(), 1);
    assert_eq!((first.stop(), second.stop()), (Ok(()), Ok(())));
}

/// The program that hangs has its mark while the loader still hangs and before there is another one, and every instance of
/// the revision sees it. The test has the book open meanwhile, as a loader does that waits for an order.
#[test]
fn a_loader_that_is_given_up_marks_the_program_that_it_is_at_at_once_and_no_other() {
    let first = stuck();
    let (book, other) = (&first.book, another_revision());
    let of = [&first.program, &program(), &other].map(|it| book.orders(it));
    assert_eq!(of.each_ref().map(Orders::is_marked), [false; 3]);
    let open = book.shared.open();
    book.end_turn();
    assert_eq!(of.each_ref().map(Orders::is_marked), [true, true, false]);
    drop(open);
    // So does one that starts later.
    assert!(book.orders(&program()).is_marked());
    assert!(!first.loader.has_ended());
}

#[test]
fn the_next_loader_leaves_out_every_order_for_a_program_that_hung_one_and_makes_the_others() {
    let first = stuck();
    let book = first.book;
    // They wait behind it: the same revision for another instance, and another program.
    let (same, other) = (program(), another_revision());
    let waits = [&same, &other].map(|it| book.orders(it).order());
    book.end_turn();
    let second = start(&book);
    assert_eq!(comes(&waits[1]), "engine");
    let later = [&same, &other].map(|it| book.orders(it).order());
    assert_eq!(comes(&later[1]), "engine");
    // Whatever comes back is dropped, and the first one does nothing more.
    first.program.faults.panic_at(&[Place::Drop]);
    drop(first.hangs);
    wait_until("the first one ends", || first.loader.has_ended());
    assert_eq!(first.program.faults.panics_left(), 0);
    for ticket in [&first.ticket, &waits[0], &later[0]] {
        assert!(ticket.look().is_none());
    }
    assert_eq!(comes(&book.orders(&other).order()), "engine");
    assert!(same.faults.makers().is_empty());
    // Its own end was in order, and the second one works on.
    assert_eq!((first.loader.stop(), second.has_ended()), (Ok(()), false));
    assert_eq!(second.stop(), Ok(()));
}

/// The loader hangs with an engine in its hand that no instance ever gets.
#[test]
fn an_engine_counts_until_the_loader_that_was_given_up_with_it_lets_go_of_it() {
    let (book, program) = (OrderBook::default(), program());
    let takes = Footprint::of(&program, 0);
    let hangs = program.faults.stop_at(Place::Compare);
    let ticket = book.orders(&program).order();
    let first = start(&book);
    hangs.wait();
    book.end_turn();
    let second = start(&book);
    assert_eq!(comes(&book.orders(&another_revision()).order()), "engine");
    assert_eq!(takes.held(), (1, 1));
    drop(hangs);
    wait_until("the first one ends", || first.has_ended());
    assert_eq!(takes.held(), (1, 0));
    assert!(ticket.look().is_none());
    assert_eq!((first.stop(), second.stop()), (Ok(()), Ok(())));
}

/// The first one ended in the middle of an order, as after a panic of its own that nobody caught. Whoever begins the next
/// turn finds that, also when nobody ended the one before.
#[test]
fn an_order_that_was_under_way_is_not_taken_again_whatever_ended_the_loader_and_the_rest_are() {
    let book = OrderBook::default();
    let (at, waits) = (program(), another_revision());
    let tickets = [&at, &waits].map(|it| book.orders(it).order());
    let turn = book.next_turn();
    assert!(matches!(turn.next(Duration::ZERO), Next::Make(_)));
    drop(turn);

    let loader = start(&book);
    assert_eq!(comes(&tickets[1]), "engine");
    assert!(tickets[0].look().is_none() && at.faults.makers().is_empty());
    assert!(book.orders(&at).is_marked() && !book.orders(&waits).is_marked());
    assert_eq!(loader.stop(), Ok(()));
}

/// It ends or hangs where it marks its heartbeat. The test makes the steps of the loader itself.
#[test]
fn a_loader_that_is_given_up_between_two_orders_marks_no_program() {
    let book = OrderBook::default();
    let orders = book.orders(&program());
    let tickets = [orders.order(), orders.order()];
    let turn = book.next_turn();
    let Next::Make(order) = turn.next(Duration::ZERO) else {
        panic!("it is an order");
    };
    turn.make(order);
    book.end_turn();
    assert!(!orders.is_marked());
    // It has done nothing more when it comes back.
    assert!(matches!(turn.next(Duration::ZERO), Next::Over));
    assert_eq!(comes(&tickets[0]), "engine");
    assert!(tickets[1].look().is_none());
    book.work_off();
    assert_eq!(comes(&tickets[1]), "engine");
}

/// Whoever asked for it may have given it up by then, and were it at an order, a good program would have a mark. On a slow
/// machine this may miss a loader that does not wait. It never finds fault with one that does.
#[test]
fn a_loader_that_was_not_told_to_begin_does_no_order_and_shows_no_progress() {
    let book = OrderBook::default();
    let ticket = book.orders(&program()).order();
    let heartbeat = Heartbeat::default();
    let mut pulse = heartbeat.pulse();
    let waits = book.next_turn().start(heartbeat).unwrap();
    let came = ticket.handed.recv_timeout(Duration::from_millis(300));
    assert!(came.is_err() && !waits.has_ended());
    assert!(!pulse.look(Duration::from_secs(1)).is_zero());
    waits.begin();
    assert_eq!(comes(&ticket), "engine");
    assert_eq!(waits.stop(), Ok(()));
}

/// Neither of them comes to an order, not even to one that has waited all the time.
#[test]
fn a_loader_that_comes_too_late_or_never_begins_does_no_order_and_ends() {
    let book = OrderBook::default();
    let ticket = book.orders(&program()).order();
    let never_begins = book.next_turn().start(Heartbeat::default()).unwrap();
    assert!(!never_begins.has_ended());
    assert_eq!(never_begins.stop(), Ok(()));
    assert!(ticket.look().is_none());

    // Its turn was over before its thread was there, and another one works.
    let late = book.next_turn();
    let works = start(&book);
    let late = late.start(Heartbeat::default()).unwrap();
    late.begin();
    wait_until("it ends", || late.has_ended());
    assert_eq!(comes(&ticket), "engine");
    assert_eq!(comes(&book.orders(&program()).order()), "engine");
    assert_eq!((late.stop(), works.stop()), (Ok(()), Ok(())));
}

/// The two come to the end of the order at about the same time, and each is the first one now and then. Either the order is
/// done, or the program has its mark.
#[test]
fn an_order_is_done_or_its_program_is_marked_and_never_both_or_neither() {
    let key = program().key;
    let mut done = 0;
    for round in 0..1000_u32 {
        let turns = Turns::default();
        let mark = turns.mark(key);
        let turn = turns.end();
        assert!(turns.takes(turn, &mark));
        let goes_on = AtomicBool::new(false);
        let waits = |rounds: u32| (0..rounds * 50).for_each(|_| std::hint::spin_loop());
        let is_done = thread::scope(|scope| {
            let makes = scope.spawn(|| {
                while !goes_on.load(Ordering::Acquire) {
                    thread::yield_now();
                }
                waits(round.saturating_sub(500));
                turns.is_done(turn, &mark)
            });
            goes_on.store(true, Ordering::Release);
            waits(500_u32.saturating_sub(round));
            turns.end();
            makes.join().unwrap()
        });
        assert_ne!(is_done, mark.is_set(), "{round}");
        assert!(turns.is_over(turn) && !turns.takes(turn, &mark));
        done += u32::from(is_done);
    }
    assert!((1..1000).contains(&done), "one was always first: {done}");
}

#[test]
fn the_orders_that_a_loader_left_are_done_by_the_next_one() {
    let book = OrderBook::default();
    let first = start(&book);
    assert_eq!(comes(&book.orders(&program()).order()), "engine");
    assert_eq!(first.stop(), Ok(()));
    let left = [program(), program()].map(|it| book.orders(&it).order());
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
    assert_eq!(comes(&book.orders(&program()).order()), "engine");
    let second = start(&book);
    wait_until("the first one ends", || first.has_ended());
    assert_eq!(comes(&book.orders(&program()).order()), "engine");
    assert_eq!((first.stop(), second.stop()), (Ok(()), Ok(())));
}

/// The turn ends here by hand, at the moment between the end of the wait and the taking.
#[test]
fn an_order_that_a_loader_hears_of_after_its_turn_is_the_first_one_of_the_next_and_condemns_no_program()
 {
    let book = OrderBook::default();
    let (heard, behind) = (program(), another_revision());
    let first = book.next_turn();
    // Its state stays with it. The next loader would make a fresh engine otherwise, and nobody would hear why.
    let state = stored(&state_after_a_minute());
    let ticket = book.orders(&heard).order_with(Some(state));
    let mut open = first.open().unwrap();
    let Some(Asked::For(order)) = open.hear(Duration::ZERO) else {
        panic!("it is an order");
    };
    book.end_turn();
    assert!(matches!(first.take(&mut open, order), Next::Over));
    drop(open);

    // The one behind it hangs, so the first can only be done before it.
    let hangs = behind.faults.hang();
    let waits = book.orders(&behind).order();
    let next = start(&book);
    assert_eq!(comes(&ticket), "restored");
    hangs.until_it_hangs();
    drop(hangs);
    assert_eq!(comes(&waits), "engine");
    assert_eq!(next.stop(), Ok(()));
}

/// The loader hangs, so nobody takes one of them.
#[test]
fn hundreds_of_orders_wait_beside_a_loader_that_hangs_and_none_of_those_who_order_does() {
    let it = stuck();
    let orders = it.book.orders(&another_revision());
    let ordering = thread::spawn(move || {
        let tickets = (0..500).map(|_| orders.order());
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
    drop(book.orders(&gone).order());
    let ticket = book.orders(&wanted).order();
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
    assert_eq!(comes(&it.book.orders(&program()).order()), "engine");
    assert_eq!(it.program.faults.panics_left(), 0);
    assert_eq!(it.loader.stop(), Ok(()));
}

#[test]
fn a_stop_wakes_a_loader_that_waits_and_waits_for_one_that_makes_an_engine() {
    let idle = start(&OrderBook::default());
    assert_eq!(idle.stop(), Ok(()));

    let it = stuck();
    let waits = it.book.orders(&program()).order();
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

/// No panic of an engine gets that far, so the thread here is another one. Whoever finds that it has ended drops it.
#[test]
fn a_loader_that_died_is_stopped_or_dropped_though_dropping_what_it_died_of_panics() {
    let died = || Loader {
        running: Thread::spawn("dies", || panic_any(DiesAgain)).unwrap(),
        begins: channel().0,
        ends: Ends {
            stops: Arc::default(),
            wakes: OrderBook::default().queue,
        },
    };
    assert_eq!(died().stop(), Err(LoaderDied));
    let died = died();
    wait_until("it has died", || died.has_ended());
    drop(died);
}

#[test]
fn a_loader_that_is_dropped_ends_by_itself() {
    let book = OrderBook::default();
    let loader = start(&book);
    assert_eq!(comes(&book.orders(&program()).order()), "engine");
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
    let orders = [&hanging, &program()].map(|it| book.orders(it).order());
    hangs.until_it_hangs();
    has_marked();
    assert!(!has_marked());
    drop(hangs);
    assert_eq!(orders.each_ref().map(comes), ["engine"; 2]);
    wait_until("it marks again", &mut has_marked);
    assert_eq!(loader.stop(), Ok(()));
}
