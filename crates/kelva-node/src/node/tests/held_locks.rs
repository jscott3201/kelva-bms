//! A part that hangs with its lock in its hand. Whoever asks how it is doing waits for that lock, and it never comes free.
//!
//! The part blocks its thread, and what the node asks it by waits for a lock that the test holds. The time is real,
//! because a paused clock stands still while a thread waits. Some tests move such a clock by hand.

use std::future::pending;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use kelva_base::supervision::faults::{Fault, Injected};
use kelva_bench_device::Point as Simulated;
use serde_json::json;
use tokio::runtime::Handle;
use tokio::select;
use tokio::sync::mpsc::unbounded_channel;
use tokio::time::{self, advance, sleep, timeout};

use super::building::{Building, Log, ON, Running, SECOND, left, on_each_line};
use super::failing::assert_the_next_start_goes_on;
use super::recording::{counts, last};
use super::remaining::MORE_THAN_TWO_LINES;
use super::telling::answered;
use crate::node::aside::{READ, aside};
use crate::node::claims::PATIENCE;
use crate::node::supervisor::tests::hanging::wait_until;
use crate::node::{ClaimsNotKnown, CoreFault, Node, Part, StepEnd, Stopped, Why};

const FAN: Simulated = Simulated::SupplyFanCommand;

/// Longer than any test here takes. A node that waits for the lock itself would hang the test for good.
const TOO_LONG: Duration = Duration::from_secs(60);

/// Somebody who holds a lock.
struct Holder {
    lets_go: Sender<()>,
    holds: JoinHandle<bool>,
}

impl Holder {
    fn of<T: Send + 'static>(lock: &Arc<Mutex<T>>) -> Self {
        let (lets_go, told) = channel::<()>();
        let (tell, is_held) = channel();
        let lock = Arc::clone(lock);
        let holds = thread::spawn(move || {
            let _held = lock.lock().unwrap();
            tell.send(()).unwrap();
            told.recv_timeout(TOO_LONG) != Err(RecvTimeoutError::Timeout)
        });
        is_held.recv().unwrap();
        Self { lets_go, holds }
    }

    fn let_go(self) {
        drop(self.lets_go);
        assert!(self.holds.join().unwrap(), "the node waited for the lock");
    }
}

/// A question to a part of the node.
pub type Asks<T> = Arc<dyn Fn() -> T + Send + Sync>;

/// Has whoever asks this wait for the lock first.
fn behind<T: 'static, Held: Send + 'static>(lock: &Arc<Mutex<Held>>, asks: &mut Asks<T>) {
    let (lock, asked) = (Arc::clone(lock), Arc::clone(asks));
    *asks = Arc::new(move || {
        drop(lock.lock().unwrap());
        asked()
    });
}

/// Calls `held_up` with the number of each question first, counted from 1 on, on the thread that asks it.
pub fn count<T: 'static>(asks: &mut Asks<T>, held_up: impl Fn(usize) + Send + Sync + 'static) {
    let (asked, before) = (Arc::clone(asks), AtomicUsize::new(0));
    *asks = Arc::new(move || {
        held_up(1 + before.fetch_add(1, Ordering::SeqCst));
        asked()
    });
}

/// Has whoever asks this panic on a thread that runs tasks. All of them would wait there for the lock of the part.
fn only_aside<T: 'static>(asks: &mut Asks<T>) {
    let asked = Arc::clone(asks);
    *asks = Arc::new(move || {
        Handle::current().block_on(async {});
        asked()
    });
}

/// Starts a node that holds the fan, and has `part` hang with its lock in its hand.
async fn start_and_hang(part: Part) -> (Building, Running, String, Holder, Injected) {
    let building = Building::new().await;
    // The health of the driver waits for this one.
    let lock = Arc::default();
    let mut running = building.start_flapping(&lock, &Arc::default()).await;
    let claim = running.turn_on_the_fan().await;
    let node = &mut running.node;
    match part {
        // The health asks nearly every part, and the first that hangs holds up the whole answer.
        Part::Driver | Part::Collection => {}
        // It has its lock for microseconds at a time, and never while it marks. The supervisor asks it nothing that takes
        // the lock.
        Part::Recorder => {}
        Part::Commands => behind(&lock, &mut node.parts.authority.as_mut().unwrap().ledger),
        _ => panic!("nobody asks the {part}"),
    }
    let holder = Holder::of(&lock);
    let hangs = node.parts.supervisor.put_in(part, Fault::Block);
    wait_until("the part hangs", || hangs.is_taken());
    // Its thread can be one that the others need.
    node.parts.supervisor.judge_only(&[part]);
    (building, running, claim, holder, hangs)
}

/// Fifteen looks, a second apart. The task of the node asks for the health of its parts meanwhile, and waits.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_core_part_that_holds_its_lock_for_good_ends_the_process_and_the_claims_are_kept() {
    for part in [Part::Collection, Part::Commands, Part::Driver] {
        let (building, mut running, claim, holder, hangs) = start_and_hang(part).await;
        let looker = running.node.parts.supervisor.looker();
        let looks = async {
            let mut looks = 0;
            while looker.look_after(SECOND, &building.clock, &building.exits) {
                looks += 1;
                assert!(looks < 15, "the process goes on without the {part}");
                sleep(SECOND / 100).await;
            }
        };
        select! {
            why = running.node.until_it_is_to_stop() => panic!("{why:?}"),
            () = looks => {}
        }
        assert_eq!(building.exits.take(), [CoreFault::Silent(part)]);
        holder.let_go();
        drop((hangs, looker));
        building.exits.let_go();
        running.crash().await;
        assert_the_next_start_goes_on(&building, &claim).await;
    }
}

/// Stops a node while `part` holds its lock, for `limit` at most. Each question that the node asks is stuck by then.
async fn stop_past(part: Part, limit: Duration) -> (Building, Stopped, String) {
    let (building, mut running, claim, holder, hangs) = start_and_hang(part).await;
    let node = &mut running.node;
    let runs = timeout(2 * SECOND, node.until_it_is_to_stop()).await;
    assert!(runs.is_err(), "{runs:?}");
    let began = Instant::now();
    running.ask.send_replace(true);
    assert_eq!(node.until_it_is_to_stop().await, Why::Asked);
    let stopped = running.node.stop().await;
    let took = began.elapsed();
    assert!(took < limit, "{took:?}");
    assert!(!building.exits.has_one());
    assert!(!stopped.is_in_order());
    holder.let_go();
    drop(hangs);
    (building, stopped, claim)
}

fn given_up(stopped: &Stopped) -> Vec<Part> {
    let steps = stopped.steps.iter();
    let given_up = steps.filter(|(_, end)| *end == StepEnd::TookTooLong);
    given_up.map(|(part, _)| *part).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_releases_every_claim_while_the_collection_holds_its_lock() {
    let (building, stopped, _) = stop_past(Part::Collection, 15 * SECOND).await;
    assert_eq!(given_up(&stopped), [Part::Collection]);
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
}

/// Its step takes the fifteen seconds that the recorder has.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_releases_every_claim_while_the_recorder_hangs_and_counts_what_is_not_stored() {
    let (building, stopped, _) = stop_past(Part::Recorder, 30 * SECOND).await;
    assert_eq!(given_up(&stopped), [Part::Recorder]);
    assert!(stopped.events.is_some());
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
}

/// Its task hangs, and so does whoever asks how it is, at a lock of the test. An order goes past both. It would wait for the
/// lock of the driver itself, which is free here.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_releases_every_claim_while_the_driver_holds_its_lock() {
    let (building, stopped, _) = stop_past(Part::Driver, 15 * SECOND).await;
    assert_eq!(given_up(&stopped), [Part::Driver]);
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
}

/// Stops a node whose driver never says how it is, and gives when it was asked. A look that was given up lets go of its
/// thread, because the clock stands still as long as one waits.
async fn stop_past_a_driver_that_does_not_answer(mut node: Node) -> (Stopped, Vec<time::Instant>) {
    let driver = node.parts.driver.as_mut().unwrap();
    let (tell, mut looks) = unbounded_channel();
    let hangs = move |health| {
        let (lets_go, held) = channel::<()>();
        tell.send(lets_go).unwrap();
        let _ = held.recv();
        health
    };
    driver.read = answered(Arc::clone(&driver.read), hangs, |copy| copy);
    let mut asked = Vec::new();
    let gives_up = async {
        while let Some(_waits) = looks.recv().await {
            let since = time::Instant::now();
            asked.push(since);
            while since.elapsed() < READ + SECOND / 5 {
                advance(SECOND / 20).await;
            }
        }
        pending().await
    };
    let stopped = select! {
        stopped = node.stop() => stopped,
        never = gives_up => never,
    };
    (stopped, asked)
}

/// These are more than end until the look at the driver is given up. The driver is asked that once, and once more at its own
/// step.
#[tokio::test(start_paused = true)]
async fn a_stop_releases_every_claim_although_the_driver_never_says_how_it_is() {
    let building = Building::with_modes(12).await;
    let running = building.start("first").await;
    running.set_modes(12).await;
    building.device.answer_after(SECOND / 5);
    let (stopped, asked) = stop_past_a_driver_that_does_not_answer(running.node).await;
    assert_eq!(left(&stopped), []);
    assert!(stopped.is_in_order(), "{stopped:?}");
    assert!(
        asked.len() == 2 && asked[1] - asked[0] > 2 * READ,
        "{asked:?}"
    );
}

/// The driver does not say that the device is lost, so the stop goes by the claims alone. It has waited for a second when it
/// asks the driver. The end of the claim is decided and on the disk, and the next start carries it out.
#[tokio::test(start_paused = true)]
async fn a_stop_gives_a_silent_device_twenty_seconds_when_the_driver_never_says_how_it_is() {
    let (building, running) = Building::with_node().await;
    running.turn_on_the_fan().await;
    building.device.stop_answering();
    let (stopped, asked) = stop_past_a_driver_that_does_not_answer(running.node).await;
    building.device.resume_answering();
    let [in_the_releases, at_its_own_step] = *asked else {
        panic!("{asked:?}");
    };
    let waited = SECOND + (at_its_own_step - in_the_releases);
    assert!(
        waited >= PATIENCE && waited < PATIENCE + SECOND,
        "{waited:?}"
    );
    let recorded: Vec<_> = left(&stopped).iter().map(|it| it.is_recorded).collect();
    assert_eq!(recorded, [true]);
    drop(stopped);
    assert_eq!(building.slot(FAN).await, Some(ON));
    assert_eq!(building.ledger(), ["ending released kelva-node -"]);
    let next = building.start("second").await;
    building.until_slot(FAN, None).await;
    assert!(next.node.stop().await.is_in_order());
}

/// That nothing is known of is not the same as that there is nothing. The first look at the ledger has twenty seconds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_says_that_nobody_knows_the_claims_while_command_authority_holds_its_lock() {
    let log = Log::new();
    let (building, stopped, claim) = stop_past(Part::Commands, 40 * SECOND).await;
    assert_eq!(given_up(&stopped), [Part::Commands]);
    assert_eq!(stopped.claims, Err(ClaimsNotKnown::NotRead));
    let told = "ERROR the ledger of the claims cannot be read, so nobody knows how many are left; the next start goes \
                on with them";
    assert_eq!(log.with("the ledger of the claims"), [told]);
    drop(stopped);
    assert_eq!(counts(&building), [json!("not_known"), json!("not_known")]);
    assert_eq!(last(&building)["given_up"]["command_authority"], true);
    assert_the_next_start_goes_on(&building, &claim).await;
}

/// Nothing hangs: a machine that is short of memory took longer for a look than the last one may take. That is the look
/// before the first release, or each one while the releases are waited for.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_releases_every_claim_although_the_ledger_answers_late() {
    let stops = |late| async move {
        let (building, mut running) = Building::with_node().await;
        running.turn_on_the_fan().await;
        let time = READ + SECOND / 2;
        let is_late_since = OnceLock::new();
        let authority = running.node.parts.authority.as_mut().unwrap();
        count(&mut authority.ledger, move |number| {
            if number >= late {
                let since = is_late_since.get_or_init(Instant::now);
                thread::sleep(time.saturating_sub(since.elapsed()));
            }
        });
        let began = Instant::now();
        let stopped = running.node.stop().await;
        assert!(stopped.is_in_order(), "{late}: {stopped:?}");
        assert!(began.elapsed() >= time, "{late}: no look was late");
        assert_eq!(building.slot(FAN).await, None);
    };
    tokio::join!(stops(1), stops(6));
}

/// The lock is held from the look on that waits for the ends of the claims. What command authority has begun by then goes on,
/// and the stop waits for as long as a device has to let go of a claim, and no longer. The clock stands still while a thread
/// waits, so this moves it.
#[tokio::test(start_paused = true)]
async fn a_stop_gives_a_ledger_that_hangs_in_the_middle_of_the_releases_twenty_seconds() {
    let (building, mut running) = Building::with_node().await;
    running.turn_on_the_fan().await;
    let (lets_go, held) = channel::<()>();
    let (held, hangs_since) = (Mutex::new(held), Arc::new(OnceLock::new()));
    let since = Arc::clone(&hangs_since);
    let authority = running.node.parts.authority.as_mut().unwrap();
    count(&mut authority.ledger, move |number| {
        if number >= 6 {
            since.get_or_init(time::Instant::now);
            let _ = held.lock().unwrap().recv();
        }
    });
    let given_up = Arc::new(OnceLock::new());
    let at = Arc::clone(&given_up);
    let _lines = on_each_line(move |line| {
        if line.contains("stopped part=command authority") {
            at.get_or_init(time::Instant::now);
        }
    });
    let passes = async {
        loop {
            // The looks that do not hang take real time.
            thread::sleep(SECOND / 1000);
            advance(SECOND / 20).await;
        }
    };
    let stopped = select! {
        stopped = running.node.stop() => stopped,
        () = passes => unreachable!(),
    };
    drop(lets_go);
    let waited = *given_up.get().unwrap() - *hangs_since.get().unwrap();
    assert!(
        waited >= PATIENCE && waited < PATIENCE + 10 * SECOND,
        "{waited:?}"
    );
    assert_eq!(stopped.claims, Err(ClaimsNotKnown::NotRead));
    assert_eq!(building.slot(FAN).await, None);
    drop(stopped);
    let next = building.start("second").await;
    assert!(next.node.stop().await.is_in_order());
    assert!(building.ledger()[0].starts_with("over released kelva-node"));
}

/// A stop gives up at its first look at a ledger that hangs, so the tests above do not get to the later ones. These are
/// more claims than the command path takes in at a time, so that the stop also waits for their ends.
#[tokio::test(start_paused = true)]
async fn a_node_looks_at_its_ledger_only_from_a_thread_that_may_wait() {
    let building = Building::with_modes(MORE_THAN_TWO_LINES).await;
    let mut running = building.start("first").await;
    running.set_modes(MORE_THAN_TWO_LINES).await;
    building.device.answer_after(SECOND / 10);
    let node = &mut running.node;
    only_aside(&mut node.parts.authority.as_mut().unwrap().ledger);
    let runs = timeout(2 * SECOND, node.until_it_is_to_stop()).await;
    assert!(runs.is_err(), "{runs:?}");
    let stopped = running.node.stop().await;
    assert!(stopped.is_in_order(), "{stopped:?}");
    assert_eq!(left(&stopped), []);
}

/// Each read has a thread of its own, so one that hangs costs the next one nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_read_of_a_part_is_given_up_after_two_seconds_and_holds_up_no_other_one() {
    let lock = Arc::new(Mutex::new(7));
    let holder = Holder::of(&lock);
    let reads = Arc::clone(&lock);
    let began = Instant::now();
    let hangs = aside(READ, move || *reads.lock().unwrap());
    let others = async {
        for number in 0..100 {
            assert_eq!(aside(READ, move || number).await, Some(number));
        }
        began.elapsed()
    };
    let (read, others) = tokio::join!(hangs, others);
    assert_eq!(read, None);
    assert!(began.elapsed() >= READ && others < READ, "{others:?}");
    holder.let_go();
    assert_eq!(aside(READ, move || *lock.lock().unwrap()).await, Some(7));
    assert_eq!(aside(READ, || panic!("a bug")).await, None::<()>);
}
