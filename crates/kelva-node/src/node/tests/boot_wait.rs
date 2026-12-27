//! What becomes of a value on the equipment when the machine starts anew and its clock is not known yet: from the kernel and
//! the journal to the requests at the device.
//!
//! The clock of the node goes on only as a test says, because the supervisor looks at it once a second of real time. So
//! whatever the node does again after a time never comes while a test waits, unless the test [lets time go
//! on](Building::while_time_goes_on). The ledger is like that: after 800 ms at a store that another writer has, it leaves the
//! store alone for a second.

use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, UNIX_EPOCH};

use bacnet_encoding::apdu::{Apdu, decode_apdu};
use bacnet_encoding::npdu::decode_npdu;
use bacnet_types::enums::ConfirmedServiceChoice;
use kelva_bench_device::Point as Simulated;
use kelva_points::command::Claim;
use serde_json::{Value as Json, json};
use tokio::select;
use tokio::time::sleep;

use super::building::{Building, Log, ON, Running, SECOND, boot, fan, until};
use super::counting::ask;

const FAN: Simulated = Simulated::SupplyFanCommand;
const MINUTE: Duration = Duration::from_secs(60);

/// How long the machine is without power. Its time of day stands still meanwhile, because it has no clock chip.
const OFF: Duration = Duration::from_secs(20 * 60);

const EXPIRED: &str = "over expired - expired";
const RESTARTED: &str = "over restarted - restarted";
const IN_FORCE: &str = "applied - - -";

/// A building whose machine is back after a loss of power. The node has a value on the fan, which was to last for so many
/// minutes. Gives the id of its claim too.
async fn after_a_loss_of_power(minutes: u32) -> (Building, String) {
    let building = Building::new().await;
    building.system.says(true);
    let node = building.start("first").await;
    let value = json!({"kind": "boolean", "boolean": true});
    let ends = json!({"after_ms": minutes * 60_000});
    let (_, claim) = node.api.command_that_ends(fan(), value, ends).await;
    assert!(claim["ends"]["at"].is_string(), "{claim}");
    node.crash().await;
    building.time.abort();
    let stood_still = building.clock.clock().now().civil();
    building.clock.advance(OFF);
    building.clock.set_civil(stood_still);
    building.system.says(false);
    assert_eq!(building.writes(), 1);
    (building, claim["id"].as_str().unwrap().to_owned())
}

impl Building {
    /// How many requests of the node have written to a slot or emptied one.
    pub fn writes(&self) -> usize {
        let frames = self.link.sent_by_node().into_iter();
        let writes = frames.filter(|frame| {
            let npdu = decode_npdu(frame.clone()).unwrap();
            let apdu = (!npdu.is_network_message()).then(|| decode_apdu(npdu.payload).unwrap());
            let write = ConfirmedServiceChoice::WRITE_PROPERTY;
            matches!(apdu, Some(Apdu::ConfirmedRequest(request)) if request.service_choice == write)
        });
        writes.count()
    }

    /// Lets time go on for the node and its device.
    async fn pass(&self, time: Duration) {
        for _ in 0..time.as_secs() {
            self.clock.advance(SECOND);
            sleep(SECOND).await;
        }
    }

    /// Does `work` while time goes on for the node, as fast as for the runtime of the test.
    async fn while_time_goes_on<T>(&self, work: impl Future<Output = T>) -> T {
        let mut work = pin!(work);
        loop {
            select! {
                biased;
                done = &mut work => return done,
                () = sleep(SECOND) => self.clock.advance(SECOND),
            }
        }
    }

    /// Waits until the supervisor has looked at the clock as it is now, and everybody could do what follows.
    async fn is_looked_at(&self) {
        // The first look is over when the second one asks.
        for _ in 0..2 {
            let has_asked = Arc::new(AtomicBool::new(false));
            let asks = Arc::clone(&has_asked);
            self.system
                .after_an_answer(move || asks.store(true, Ordering::SeqCst));
            let asked = || has_asked.load(Ordering::SeqCst);
            until("the node looks at the clock", asked).await;
        }
        sleep(5 * SECOND).await;
    }

    /// The clock shows a time from now on that is so far behind the right one.
    fn is_behind(&self, by: Duration, right: Duration) {
        let now = self.clock.clock().now().monotonic().since_origin();
        self.clock.set_civil(UNIX_EPOCH + right + now - by);
    }

    /// The machine has taken its time from a clock chip that shows the same.
    fn chip_is_like_the_clock(&self) {
        let shows = self.clock.clock().now().civil();
        let shows = shows.duration_since(UNIX_EPOCH).unwrap().as_secs();
        self.system.chip("rtc0", "1\n", &format!("{shows}\n"));
    }

    /// The time of day at which the boot clock was at zero. It is the right one until the loss of power.
    fn right(&self) -> Duration {
        let now = self.clock.clock().now();
        let civil = now.civil().duration_since(UNIX_EPOCH).unwrap();
        civil + OFF - now.monotonic().since_origin()
    }

    /// Does this to the store while no node runs.
    fn alter(&self, how: &str) {
        let store = rusqlite::Connection::open(self.store()).unwrap();
        store.execute_batch(how).unwrap();
    }

    /// The value is on the fan and in force, and nobody knows for how long.
    async fn is_undecided(&self, node: &Running, claim: &str) {
        let (_, claim) = node.api.get(&format!("/api/v0/claims/{claim}")).await;
        assert_eq!(claim["state"], json!({"is": "applied"}), "{claim}");
        assert_eq!(claim["ends"]["left_ms"], Json::Null, "{claim}");
        assert_eq!(self.ledger(), [IN_FORCE]);
        assert_eq!((self.slot(FAN).await, self.writes()), (Some(ON), 1));
    }

    /// Waits for the request that empties the slot, and the clock of the node stands still. So a release that comes later
    /// than now by that clock is never seen here.
    ///
    /// The release gives a slow disk a moment of real time first, and then it goes also when the store does not have the end
    /// of the claim. The store can get that later.
    async fn until_the_release(&self) {
        until("the value is released", || self.writes() > 1).await;
    }

    /// The value is gone from the fan after one request, which comes [now](Self::until_the_release), and the ledger has this
    /// of its claim. That stays so.
    async fn is_released_once(&self, row: &str) {
        self.until_the_release().await;
        let has_the_end = until("the claim is over", || self.ledger() == [row]);
        self.while_time_goes_on(has_the_end).await;
        self.pass(3 * MINUTE).await;
        assert_eq!(self.ledger(), [row]);
        assert_eq!((self.slot(FAN).await, self.writes()), (None, 2));
    }
}

/// Waits until the node has decided in this run of the boot clock how long its claim still lasts. It holds that in memory
/// first, and the store can get it later.
async fn until_it_is_decided(node: &Running, run: &str) {
    let commands = &node.node.parts.authority.as_ref().unwrap().commands;
    let is_of_the_run = |claim: &Claim| claim.hold.as_ref().unwrap().boot == boot(run);
    let is_decided = || matches!(&commands.open_claims()[..], [claim] if is_of_the_run(claim));
    until("the claim is decided", is_decided).await;
}

/// How much of the claim is left, in seconds.
async fn left(node: &Running, claim: &str) -> u64 {
    let (_, claim) = node.api.get(&format!("/api/v0/claims/{claim}")).await;
    claim["ends"]["left_ms"].as_u64().unwrap() / 1000
}

#[tokio::test(start_paused = true)]
async fn a_value_whose_time_is_over_is_released_once_and_not_before_the_time_service_has_answered()
{
    let (building, claim) = after_a_loss_of_power(10).await;
    let right = building.right();
    let node = building.start("second").await;
    building.pass(20 * SECOND).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    building.is_behind(Duration::ZERO, right);
    building.system.says(true);
    building.is_released_once(EXPIRED).await;
    let _ = node.node.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_time_service_that_never_answers_has_the_value_released_after_two_minutes() {
    let (building, claim) = after_a_loss_of_power(60).await;
    let node = building.start("second").await;
    building.pass(119 * SECOND).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    building.pass(SECOND).await;
    building.is_released_once(RESTARTED).await;
    let _ = node.node.stop().await;
}

/// The ledger gives up at the store before the release is sent. It asks again a second later.
#[tokio::test(start_paused = true)]
async fn a_store_that_is_busy_when_the_wait_ends_keeps_no_value_on_the_equipment() {
    let (building, claim) = after_a_loss_of_power(60).await;
    let node = building.start("second").await;
    building.pass(119 * SECOND).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    let other = rusqlite::Connection::open(building.store()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    building.pass(SECOND).await;
    building.until_the_release().await;
    assert_eq!(building.ledger(), [IN_FORCE]);
    drop(other);
    building.is_released_once(RESTARTED).await;
    let _ = node.node.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_kill_during_the_wait_makes_it_no_longer_and_no_claim_is_decided_twice() {
    let log = Log::new();
    let (building, claim) = after_a_loss_of_power(60).await;
    let node = building.start("second").await;
    building.pass(MINUTE).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    node.crash().await;
    let node = building.start("second").await;
    building.pass(59 * SECOND).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    building.pass(SECOND).await;
    building.is_released_once(RESTARTED).await;
    node.crash().await;
    let node = building.start("second").await;
    building.is_released_once(RESTARTED).await;
    assert_eq!(log.with("a write is to end").len(), 1);
    let _ = node.node.stop().await;
}

#[tokio::test(start_paused = true)]
async fn an_orderly_stop_during_the_wait_releases_the_value_once_and_leaves_nothing() {
    let (building, claim) = after_a_loss_of_power(60).await;
    let node = building.start("second").await;
    building.pass(20 * SECOND).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    // The clock stands still until the release. Only then may the stop wait for the store.
    let mut stop = pin!(node.node.stop());
    let stopped = select! {
        biased;
        stopped = &mut stop => stopped,
        () = building.until_the_release() => building.while_time_goes_on(stop).await,
    };
    assert!(stopped.is_in_order(), "{:?}", stopped.claims);
    assert_eq!(building.ledger(), ["over released kelva-node released"]);
    assert_eq!((building.slot(FAN).await, building.writes()), (None, 2));
}

/// The third boot has a wait of its own, and what is left of the claim is counted from when it was made.
#[tokio::test(start_paused = true)]
async fn a_second_restart_of_the_machine_during_the_wait_begins_it_again_and_gives_no_time() {
    let (building, claim) = after_a_loss_of_power(60).await;
    let right = building.right();
    let node = building.start("second").await;
    building.pass(100 * SECOND).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    node.crash().await;
    let node = building.start("third").await;
    building.pass(100 * SECOND).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    building.is_behind(Duration::ZERO, right);
    building.system.says(true);
    until_it_is_decided(&node, "third").await;
    // 60 minutes, of which 20 went by without power and 200 seconds since.
    let left = left(&node, &claim).await;
    assert!((36 * 60..37 * 60).contains(&left), "{left}");
    building.pass(3 * MINUTE).await;
    assert_eq!((building.slot(FAN).await, building.writes()), (Some(ON), 1));
    let decided_in = "SELECT ends_in_boot FROM points_claim";
    assert_eq!(ask(&building, decided_in), ["third"]);
    let _ = node.node.stop().await;
}

/// The question to the kernel has no answer any more, and only the thread that asks it could say that the wait is over.
#[tokio::test(start_paused = true)]
async fn a_look_at_the_clock_that_hangs_during_the_wait_keeps_no_value_for_longer_than_ten_minutes()
{
    let log = Log::new();
    let (building, claim) = after_a_loss_of_power(10).await;
    let node = building.start("second").await;
    building.is_looked_at().await;
    let (hangs, has_begun) = mpsc::channel();
    // The thread goes on when this is dropped, also when the test fails.
    let (goes_on, hears) = mpsc::channel::<()>();
    building.system.after_an_answer(move || {
        let _ = hangs.send(());
        let _ = hears.recv();
    });
    until("the look hangs", || has_begun.try_recv().is_ok()).await;
    building.pass(599 * SECOND).await;
    building.is_undecided(&node, &claim).await;
    let warns = "claims from before the machine started wait no longer";
    assert_eq!(log.with(warns), [""; 0]);
    building.pass(SECOND).await;
    building.is_released_once(RESTARTED).await;
    assert_eq!(log.with(warns).len(), 1);
    drop(goes_on);
    building.is_looked_at().await;
    building.is_released_once(RESTARTED).await;
    assert_eq!(log.with(warns).len(), 1);
    let _ = node.node.stop().await;
}

// The next process of a boot goes on from the journal. What a kill or the disk has kept out of that can make it trust the
// clock more than the one before. In each of these the store has lost the decision on the claim as well, because one that
// it has is never made again. Where somebody has set the clock by hand, it is ten minutes behind the right time, so a wrong
// yes gives the claim ten minutes more.

/// The claim is as it was before this boot, as when the disk has refused what the node decided.
const NOT_DECIDED: &str = "\
UPDATE points_claim SET ends_in_boot = 'first', ends_boot_ns = made_boot_ns + length_ns, state = 'unconfirmed'";

/// How often the journal has this reason for the trust in this boot.
fn told(building: &Building, reason: &str) -> usize {
    let told = "SELECT 'one' FROM base_journal WHERE kind = 'node.clock.trust_changed' AND boot = 'second'";
    ask(
        building,
        &format!("{told} AND body ->> '$.after.reason' = '{reason}'"),
    )
    .len()
}

#[tokio::test(start_paused = true)]
async fn a_first_synchronisation_that_the_journal_misses_does_not_end_the_wait_of_the_next_process()
{
    let (building, claim) = after_a_loss_of_power(60).await;
    let right = building.right();
    let node = building.start("second").await;
    // The wait of the next process is the same one only when the journal has the first look.
    let has_the_first_look = || told(&building, "no_battery_backed_clock") == 1;
    until("the journal has the first look", has_the_first_look).await;
    building.pass(10 * SECOND).await;
    building.is_behind(Duration::ZERO, right);
    building.system.says(true);
    until_it_is_decided(&node, "second").await;
    node.crash().await;
    // It had to wait for its minute.
    assert_eq!(told(&building, "synchronised"), 0);
    building.alter(NOT_DECIDED);
    building.system.says(false);
    building.is_behind(10 * MINUTE, right);
    let node = building.start("second").await;
    building.pass(109 * SECOND).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    building.pass(SECOND).await;
    building.is_released_once(RESTARTED).await;
    let _ = node.node.stop().await;
}

/// The clock of a boot was trusted for the first of these reasons, and the wait was over. The journal misses that the reason
/// was another one when the node was killed. So the next process still trusts the clock, but not when somebody has set it.
async fn the_next_process_judges_by_a_clock_that_nobody_has_set(trusted: &str, missing: &str) {
    for is_set in [false, true] {
        let (building, claim) = after_a_loss_of_power(60).await;
        let right = building.right();
        building.is_behind(Duration::ZERO, right);
        if trusted == "synchronised" {
            building.system.says(true);
        } else {
            building.chip_is_like_the_clock();
        }
        let node = building.start("second").await;
        building.is_looked_at().await;
        if missing == "synchronised" {
            building.system.says(true);
        } else {
            building.system.cannot_say();
        }
        building.is_looked_at().await;
        node.crash().await;
        assert_eq!((told(&building, trusted), told(&building, missing)), (1, 0));
        building.alter(NOT_DECIDED);
        building.system.says(false);
        if is_set {
            building.is_behind(10 * MINUTE, right);
        }
        let node = building.start("second").await;
        if is_set {
            building.is_released_once(RESTARTED).await;
        } else {
            let left = left(&node, &claim).await;
            assert!((39 * 60..40 * 60).contains(&left), "{left}");
            building.pass(3 * MINUTE).await;
            assert_eq!((building.slot(FAN).await, building.writes()), (Some(ON), 1));
        }
        let _ = node.node.stop().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_chip_that_stays_the_reason_after_a_synchronisation_decides_unless_the_clock_was_set() {
    the_next_process_judges_by_a_clock_that_nobody_has_set("battery_backed_clock", "synchronised")
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_clock_of_which_nobody_can_say_anything_any_more_decides_as_kept_unless_it_was_set() {
    the_next_process_judges_by_a_clock_that_nobody_has_set("synchronised", "cannot_say").await;
}

/// The node looks as for the first time in this boot, so it waits anew.
#[tokio::test(start_paused = true)]
async fn a_boot_of_which_the_journal_has_nothing_begins_the_wait_again() {
    let (building, claim) = after_a_loss_of_power(60).await;
    let right = building.right();
    let node = building.start("second").await;
    building.pass(MINUTE).await;
    node.crash().await;
    building.alter("DELETE FROM base_journal WHERE boot = 'second'");
    building.is_behind(10 * MINUTE, right);
    let node = building.start("second").await;
    building.pass(119 * SECOND).await;
    building.is_looked_at().await;
    building.is_undecided(&node, &claim).await;
    building.pass(SECOND).await;
    building.is_released_once(RESTARTED).await;
    let _ = node.node.stop().await;
}

/// The one case in which a wrong clock ends the wait: somebody has set the chip too, and nothing of this boot is on the disk.
/// The chip then counts as at any first look. The claim gets the ten minutes more, and no process after that gives it any.
#[tokio::test(start_paused = true)]
async fn a_clock_and_a_chip_that_are_set_wrong_give_a_claim_what_they_are_behind_and_once() {
    let (building, claim) = after_a_loss_of_power(60).await;
    let right = building.right();
    let node = building.start("second").await;
    building.pass(MINUTE).await;
    node.crash().await;
    let mut expected = 49 * 60;
    for behind in [10 * MINUTE, 20 * MINUTE] {
        building.alter("DELETE FROM base_journal WHERE boot = 'second'");
        building.is_behind(behind, right);
        building.chip_is_like_the_clock();
        let node = building.start("second").await;
        let left = left(&node, &claim).await;
        assert!((expected - 10..=expected).contains(&left), "{left}");
        building.pass(MINUTE).await;
        expected -= 60;
        assert_eq!((building.slot(FAN).await, building.writes()), (Some(ON), 1));
        node.crash().await;
    }
}
