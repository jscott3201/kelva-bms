//! A part that hangs with its lock in its hand. Whoever asks how it is doing waits for that lock, and it never comes free.
//!
//! The part blocks its thread, and what the node asks it by waits for a lock that the test holds. The time is real,
//! because a paused clock stands still while a thread waits.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use kelva_base::supervision::faults::{Fault, Injected};
use kelva_bench_device::Point as Simulated;
use serde_json::json;
use tokio::runtime::Handle;
use tokio::select;
use tokio::time::{sleep, timeout};

use super::building::{Building, Log, ON, Running, SECOND, left};
use super::failing::assert_the_next_start_goes_on;
use super::recording::{counts, last};
use super::remaining::MORE_THAN_TWO_LINES;
use crate::node::aside::{READ, aside};
use crate::node::supervisor::tests::hanging::wait_until;
use crate::node::{ClaimsNotKnown, CoreFault, Part, StepEnd, Stopped, Why};

const FAN: Simulated = Simulated::SupplyFanCommand;

/// Longer than any test here takes. A node that waits for the lock itself would hang the test for good.
const TOO_LONG: Duration = Duration::from_secs(45);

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
type Asks<T> = Arc<dyn Fn() -> T + Send + Sync>;

/// Has whoever asks this wait for the lock first.
fn behind<T: 'static, Held: Send + 'static>(lock: &Arc<Mutex<Held>>, asks: &mut Asks<T>) {
    let (lock, asked) = (Arc::clone(lock), Arc::clone(asks));
    *asks = Arc::new(move || {
        drop(lock.lock().unwrap());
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
        Part::Recorder => behind(&lock, &mut node.parts.recording.as_mut().unwrap().has_ended),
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
        drop(hangs);
        running.crash().await;
        assert_the_next_start_goes_on(&building, &claim).await;
    }
}

/// Stops a node while `part` holds its lock, for `limit` at most. Each question that the node asks is stuck by then.
async fn stop_past(part: Part, limit: Duration) -> (Building, Stopped, String) {
    stop_past_with(part, limit, |_| {}).await
}

/// The same after `more` has happened as well.
async fn stop_past_with(
    part: Part,
    limit: Duration,
    more: impl FnOnce(&Building),
) -> (Building, Stopped, String) {
    let (building, mut running, claim, holder, hangs) = start_and_hang(part).await;
    let node = &mut running.node;
    let runs = timeout(2 * SECOND, node.until_it_is_to_stop()).await;
    assert!(runs.is_err(), "{runs:?}");
    more(&building);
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
async fn a_stop_releases_every_claim_while_the_recorder_holds_its_lock() {
    let (building, stopped, _) = stop_past(Part::Recorder, 30 * SECOND).await;
    assert_eq!(given_up(&stopped), [Part::Recorder]);
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
}

/// An order goes past the part of the driver that hangs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_releases_every_claim_while_the_driver_holds_its_lock() {
    let (building, stopped, _) = stop_past(Part::Driver, 15 * SECOND).await;
    assert_eq!(given_up(&stopped), [Part::Driver]);
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
}

/// The driver does not say that the device is lost, so nobody waits for it either. The end of the claim is decided and on
/// the disk, and the next start carries it out.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_does_not_wait_for_a_silent_device_while_the_driver_holds_its_lock() {
    let silent = |building: &Building| building.device.stop_answering();
    let (building, stopped, _) = stop_past_with(Part::Driver, 20 * SECOND, silent).await;
    building.device.resume_answering();
    assert_eq!(given_up(&stopped), [Part::Driver]);
    let recorded: Vec<_> = left(&stopped).iter().map(|it| it.is_recorded).collect();
    assert_eq!(recorded, [true]);
    drop(stopped);
    assert_eq!(building.slot(FAN).await, Some(ON));
    assert_eq!(building.ledger(), ["ending released kelva-node -"]);
    let next = building.start("second").await;
    building.until_slot(FAN, None).await;
    assert!(next.node.stop().await.is_in_order());
}

/// That nothing is known of is not the same as that there is nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_says_that_nobody_knows_the_claims_while_command_authority_holds_its_lock() {
    let log = Log::new();
    let (building, stopped, claim) = stop_past(Part::Commands, 15 * SECOND).await;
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

/// A stop gives up at its first look at a ledger that hangs, so the tests above do not get to the later ones. These are
/// more claims than the command path takes in at a time, so that the stop also waits for their ends.
#[tokio::test(start_paused = true)]
async fn a_node_looks_at_its_ledger_and_its_recorder_only_from_a_thread_that_may_wait() {
    let building = Building::with_modes(MORE_THAN_TWO_LINES).await;
    let mut running = building.start("first").await;
    running.set_modes(MORE_THAN_TWO_LINES).await;
    building.device.answer_after(SECOND / 10);
    let node = &mut running.node;
    only_aside(&mut node.parts.recording.as_mut().unwrap().has_ended);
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
    let hangs = aside(move || *reads.lock().unwrap());
    let others = async {
        for number in 0..100 {
            assert_eq!(aside(move || number).await, Some(number));
        }
        began.elapsed()
    };
    let (read, others) = tokio::join!(hangs, others);
    assert_eq!(read, None);
    assert!(began.elapsed() >= READ && others < READ, "{others:?}");
    holder.let_go();
    assert_eq!(aside(move || *lock.lock().unwrap()).await, Some(7));
    assert_eq!(aside(|| panic!("a bug")).await, None::<()>);
}
