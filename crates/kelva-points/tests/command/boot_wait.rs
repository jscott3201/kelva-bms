//! The machine starts anew, and its clock is not known yet. The node waits for it, and until then no claim from before
//! ends for the sake of time.
//!
//! The [wire](crate::wire) checks that of each release that goes out, in every test of this folder. Here the requests
//! are counted.

use std::time::Duration;

use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{MonotonicTime, SimulatedClock};
use kelva_points::command::{Claim, ClaimState, EndCause, Outcome, Sent};
use tokio::time::sleep;

use crate::support::{
    FAN, Halt, MINUTE, Node, SECOND, SETPOINT, Site, boot, end_the_wait, in_run, lasting, set,
    synchronise_after, turn, waiting,
};
use crate::wire::{Fate, LONGEST_WAIT};

/// What the clock of a machine without a clock chip loses at a loss of power here.
const OFF: Duration = Duration::from_secs(20 * 60);

/// A building whose node has the setpoint for `lengths[0]` minutes and the fan for `lengths[1]`, if it is there. Then the
/// machine is without power for 20 minutes, and its time of day has stood still when it comes up.
async fn after_a_loss_of_power<const N: usize>(lengths: [u32; N]) -> (Site, [Claim; N]) {
    let site = Site::new().await;
    let node = site.start_node(boot("first", true)).await;
    let requests = [set("a", 21.0), turn("b", true)];
    let mut claims = Vec::new();
    for (length, request) in lengths.into_iter().zip(requests) {
        let claim = site.claim(&node, lasting(length * MINUTE, request)).await;
        assert_eq!(claim.state, ClaimState::Applied);
        claims.push(claim);
    }
    node.crash(&site).await;
    let stood_still = site.date();
    // Nothing of the node runs meanwhile.
    site.clock.advance(OFF);
    site.clock.set_civil(stood_still);
    (site, claims.try_into().unwrap())
}

/// The time service puts the clock right.
fn synchronise(site: &Site, trust: &SimulatedTrust) {
    site.clock.set_civil(site.date() + OFF);
    end_the_wait(trust, true);
}

/// The claim is in force, and nobody can tell how much of its time is left.
async fn assert_undecided(site: &Site, node: &Node, claim: &Claim) {
    let now = site.look_up(node, claim.id).await;
    assert_eq!((now.state, &now.ending), (ClaimState::Applied, &None));
    assert_eq!(now.hold, claim.hold);
    assert_eq!(now.time_left(&boot("second", false).id, site.now()), None);
}

/// The claim is in force until the time that it was given at the beginning.
async fn assert_in_force(site: &Site, node: &Node, claim: &Claim) {
    let now = site.look_up(node, claim.id).await;
    assert_eq!(now.state, ClaimState::Applied);
    assert_eq!(now.hold.unwrap().ends, claim.hold.as_ref().unwrap().ends);
}

async fn assert_over(site: &Site, node: &Node, claim: &Claim, cause: EndCause) {
    let now = site.look_up(node, claim.id).await;
    assert_eq!(now.state, ClaimState::Over(cause));
}

#[tokio::test(start_paused = true)]
async fn a_time_service_that_answers_after_20_seconds_finds_every_slot_untouched_and_ends_what_is_over()
 {
    let (site, [over, in_force]) = after_a_loss_of_power([15, 60]).await;
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    site.pass(18 * SECOND).await;
    for claim in [&over, &in_force] {
        assert_undecided(&site, &node, claim).await;
    }
    assert_eq!(site.sent(), (2, 0));
    synchronise(&site, &trust);
    site.pass(2 * SECOND).await;
    assert_over(&site, &node, &over, EndCause::Expired).await;
    assert_in_force(&site, &node, &in_force).await;
    assert_eq!(site.sent(), (2, 1));
    site.pass_quickly(39 * MINUTE).await;
    assert_eq!(site.sent(), (2, 1));
    site.pass_quickly(MINUTE).await;
    assert_over(&site, &node, &in_force, EndCause::Expired).await;
    assert_eq!(site.sent(), (2, 2));
}

/// One of them was made while the clock was not trusted. No clock can judge it, and it waits like the other.
#[tokio::test(start_paused = true)]
async fn a_claim_without_an_end_in_civil_time_waits_like_any_other_and_ends_then_whatever_the_clock_says()
 {
    for (was_trusted, is_trusted) in [(true, false), (false, false), (false, true)] {
        let site = Site::new().await;
        let node = site.start_node(boot("first", was_trusted)).await;
        let claim = site.claim(&node, set("a", 21.0)).await;
        node.crash(&site).await;
        let (second, trust) = waiting("second");
        let node = site.start_node(second).await;
        site.pass(2 * MINUTE).await;
        assert_undecided(&site, &node, &claim).await;
        assert_eq!(site.sent(), (1, 0));
        end_the_wait(&trust, is_trusted);
        site.pass(2 * SECOND).await;
        assert_over(&site, &node, &claim, EndCause::Restarted).await;
        assert_eq!(site.sent(), (1, 1));
    }
}

// What goes ahead during the wait, because it needs no time of day.

#[tokio::test(start_paused = true)]
async fn a_new_write_to_the_slot_goes_ahead_during_the_wait() {
    let (site, [claim]) = after_a_loss_of_power([15]).await;
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    let new = site.claim(&node, set("c", 23.0)).await;
    assert_eq!(new.outcome, Outcome::Applied);
    assert_eq!((site.held().await, site.sent()), (Some(23.0), (2, 0)));
    assert_over(&site, &node, &claim, EndCause::Replaced).await;
    // The end of the wait is nothing to a claim that is over.
    synchronise(&site, &trust);
    site.pass(MINUTE).await;
    assert_in_force(&site, &node, &new).await;
    assert_eq!(site.sent(), (2, 0));
}

#[tokio::test(start_paused = true)]
async fn a_release_by_a_person_goes_ahead_during_the_wait() {
    let (site, [released, other]) = after_a_loss_of_power([60, 60]).await;
    let node = site.start_node(waiting("second").0).await;
    let over = site.release(&node, released.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.sent(), (2, 1));
    assert_undecided(&site, &node, &other).await;
}

/// Somebody has released it, or its time was over, and the machine lost its power before the slot was empty.
#[tokio::test(start_paused = true)]
async fn an_end_that_was_decided_before_the_boot_goes_ahead_during_the_wait() {
    for cause in [EndCause::Released, EndCause::Expired] {
        let site = Site::new().await;
        let node = site.start_node(boot("first", true)).await;
        let claim = site.claim(&node, lasting(MINUTE, set("a", 21.0))).await;
        node.halt(Halt::BeforeRelease);
        if cause == EndCause::Released {
            tokio::spawn(node.release(claim.id));
        }
        site.pass(MINUTE).await;
        assert_eq!(
            node.commands.open_claims()[0]
                .ending
                .as_ref()
                .unwrap()
                .cause,
            cause
        );
        node.crash(&site).await;
        assert_eq!(site.sent(), (1, 0));
        let node = site.start_node(waiting("second").0).await;
        assert_eq!((site.held().await, site.sent()), (None, (1, 1)));
        // The release that the node may have sent before could still be under way.
        site.pass(6 * SECOND).await;
        assert_over(&site, &node, &claim, cause).await;
    }
}

/// What a node does that is stopped: it releases what is open, takes no time off, and looks what is left.
#[tokio::test(start_paused = true)]
async fn the_releases_of_an_orderly_stop_go_ahead_during_the_wait() {
    let (site, claims) = after_a_loss_of_power([15, 60]).await;
    let node = site.start_node(waiting("second").0).await;
    for claim in node.commands.open_claims() {
        site.release(&node, claim.id).await.unwrap();
    }
    let commands = node.commands.clone();
    let nothing = async move { commands.time_was_lost(Duration::ZERO).await };
    site.finish(nothing).await.unwrap();
    assert_eq!(node.commands.open_claims(), []);
    for claim in &claims {
        assert_over(&site, &node, claim, EndCause::Released).await;
    }
    assert_eq!(site.sent(), (2, 2));
}

/// Its time belongs to this run of the boot clock, also after the process alone was started again.
#[tokio::test(start_paused = true)]
async fn a_claim_of_the_same_boot_ends_in_time_during_the_wait_and_the_one_from_before_does_not() {
    for is_started_again in [false, true] {
        let (site, [before]) = after_a_loss_of_power([15]).await;
        let (second, trust) = waiting("second");
        let mut node = site.start_node(second).await;
        let request = lasting(30 * SECOND, turn("c", true));
        let claim = site.claim(&node, request).await;
        if is_started_again {
            node.crash(&site).await;
            node = site.start_node(in_run("second", &trust)).await;
        }
        assert_in_force(&site, &node, &claim).await;
        assert_eq!(site.sent(), (2, 0));
        site.pass(32 * SECOND).await;
        assert_over(&site, &node, &claim, EndCause::Expired).await;
        assert_eq!((site.slots(FAN).await, site.sent()), (vec![], (2, 1)));
        assert_undecided(&site, &node, &before).await;
    }
}

// What the clocks do meanwhile.

/// Somebody sets the clock an hour forward or back before it is known. Whatever it shows then decides nothing.
#[tokio::test(start_paused = true)]
async fn a_clock_that_is_set_during_the_wait_takes_no_time_from_a_claim_and_gives_it_none() {
    for is_ahead in [true, false] {
        let (site, [claim]) = after_a_loss_of_power([30]).await;
        let (second, trust) = waiting("second");
        let node = site.start_node(second).await;
        let set_by_an_hour = |is_forward| {
            let date = site.date();
            let hour = 60 * MINUTE;
            let date = if is_forward { date + hour } else { date - hour };
            site.clock.set_civil(date);
        };
        set_by_an_hour(is_ahead);
        site.pass(3 * SECOND).await;
        assert_undecided(&site, &node, &claim).await;
        set_by_an_hour(!is_ahead);
        synchronise(&site, &trust);
        site.pass(2 * SECOND).await;
        assert_in_force(&site, &node, &claim).await;
        assert_eq!(site.sent(), (1, 0));
    }
}

/// The first time it is wrong, and the node cannot know that. The second time changes nothing any more, so no claim gets
/// its time twice.
#[tokio::test(start_paused = true)]
async fn a_clock_that_is_synchronised_twice_decides_the_first_time_and_never_gives_more_than_the_whole_time()
 {
    let restarted = ClaimState::Over(EndCause::Restarted);
    let expired = ClaimState::Over(EndCause::Expired);
    // How long the clock has stood still when it is wrong for the first time, and what follows for 30 minutes of which 10
    // are left.
    for (behind, state) in [
        (MINUTE, ClaimState::Applied),
        (OFF - SECOND, ClaimState::Applied),
        // It is behind the time when the claim was made.
        (OFF + MINUTE, restarted),
        (Duration::ZERO, expired),
    ] {
        let (site, [claim]) = after_a_loss_of_power([30]).await;
        let (second, trust) = waiting("second");
        let node = site.start_node(second).await;
        let is_ahead = behind.is_zero();
        let wrong_by = if is_ahead { 60 * MINUTE } else { behind };
        let date = site.date() + OFF;
        site.clock.set_civil(if is_ahead {
            date + wrong_by
        } else {
            date - wrong_by
        });
        end_the_wait(&trust, true);
        site.pass(3 * SECOND).await;
        let first = site.look_up(&node, claim.id).await;
        assert_eq!(first.state, state, "{behind:?}");
        let date = site.date();
        site.clock.set_civil(if is_ahead {
            date - wrong_by
        } else {
            date + wrong_by
        });
        end_the_wait(&trust, true);
        site.pass(2 * SECOND).await;
        assert_eq!(site.look_up(&node, claim.id).await, first, "{behind:?}");
        if state == ClaimState::Applied {
            let left = site.left(&first, "second");
            assert!(left <= 30 * MINUTE, "{left:?}");
            site.pass_quickly(left).await;
            site.pass(2 * SECOND).await;
        }
        assert_eq!(site.sent(), (1, 1), "{behind:?}");
    }
}

/// The clock of the last run may have been far ahead of this one or far behind it. And the clocks jump apart while a time
/// is lost, which the civil clock shows once it is right.
#[tokio::test(start_paused = true)]
async fn a_time_of_another_run_is_never_held_against_the_clock_of_this_one() {
    for ends in [0, i64::MAX] {
        let (site, [claim]) = after_a_loss_of_power([60]).await;
        site.edit_ledger(&format!("UPDATE points_claim SET ends_boot_ns = {ends}"));
        let (second, trust) = waiting("second");
        let node = site.start_node(second).await;
        let stored = site.look_up(&node, claim.id).await.hold;
        let commands = node.commands.clone();
        let lost = async move { commands.time_was_lost(10 * MINUTE).await };
        site.finish(lost).await.unwrap();
        site.clock.set_civil(site.date() + 10 * MINUTE);
        site.pass(MINUTE).await;
        assert_eq!(site.sent(), (1, 0));
        let now = site.look_up(&node, claim.id).await;
        assert_eq!((now.state, now.hold), (ClaimState::Applied, stored));
        synchronise(&site, &trust);
        site.pass(2 * SECOND).await;
        // The lost time is gone from what is left, once.
        let left = site.left(&site.look_up(&node, claim.id).await, "second");
        let given = claim.hold.as_ref().unwrap().ends;
        let given = given.checked_duration_since(site.now()).unwrap();
        assert_eq!(left, given - 10 * MINUTE);
    }
}

/// The clock is 20 minutes fast until the time service sets it, right after another reading of it each round. So that
/// comes between any two lines of a start and of a step.
#[tokio::test(start_paused = true)]
async fn a_synchronisation_at_any_moment_gives_no_claim_up_for_the_clock_from_before() {
    for readings in 1..=40 {
        let (site, claims) = after_a_loss_of_power([60, 60]).await;
        let (second, trust) = waiting("second");
        site.clock.set_civil(site.date() + 2 * OFF);
        synchronise_after(&site, readings, &trust);
        let node = site.start_node(second).await;
        site.pass(2 * SECOND).await;
        assert!(trust.trust().now().is_trusted(), "{readings}");
        for claim in &claims {
            assert_in_force(&site, &node, claim).await;
        }
        assert_eq!(site.sent(), (2, 0), "{readings}");
    }
}

/// The time of day goes on by a minute with each reading.
#[tokio::test(start_paused = true)]
async fn every_claim_of_a_start_is_judged_by_the_same_reading() {
    fn jump(clock: SimulatedClock) {
        clock.clone().after_reading(1, move || {
            clock.set_civil(clock.clock().now().civil() + MINUTE);
            jump(clock);
        });
    }
    let (site, [one, other]) = after_a_loss_of_power([600, 600]).await;
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    synchronise(&site, &trust);
    jump(site.clock.clone());
    site.pass(2 * SECOND).await;
    let mut ends = Vec::new();
    for claim in [&one, &other] {
        let given = claim.hold.as_ref().unwrap().ends;
        let now = site.look_up(&node, claim.id).await.hold.unwrap();
        assert_eq!(now.boot, boot("second", false).id);
        ends.push(given.checked_duration_since(now.ends).unwrap());
    }
    assert_eq!(ends[0], ends[1]);
}

// No claim is left undecided after the wait.

/// The write in its place never gets to the device, and the wait ends while nobody knows that yet.
#[tokio::test(start_paused = true)]
async fn a_claim_that_comes_back_after_the_wait_is_judged_then() {
    for (minutes, cause) in [(15, Some(EndCause::Expired)), (60, None)] {
        for is_silent in [false, true] {
            let (site, [claim]) = after_a_loss_of_power([minutes]).await;
            let (second, trust) = waiting("second");
            let node = site.start_node(second).await;
            site.pass(SECOND).await;
            if is_silent {
                // The driver gets no answer when it asks what the slot holds, and sends nothing.
                site.device.stop_answering();
            } else {
                site.wire.writes_are(Fate::Lost);
            }
            let answer = tokio::spawn(node.commands.write(set("c", 23.0)));
            site.pass(SECOND).await;
            assert!(!answer.is_finished());
            synchronise(&site, &trust);
            site.pass_until(SECOND, || answer.is_finished()).await;
            let never = answer.await.unwrap().claim.unwrap();
            site.device.resume_answering();
            site.wire.writes_are(Fate::Arrives);
            site.pass(MINUTE).await;
            let never = site.look_up(&node, never.id).await;
            assert!(!never.is_open());
            assert_eq!(never.write.sent == Sent::No, is_silent, "{never:?}");
            match cause {
                Some(cause) => assert_over(&site, &node, &claim, cause).await,
                None => assert_in_force(&site, &node, &claim).await,
            }
            let sent = (1 + usize::from(!is_silent), usize::from(cause.is_some()));
            assert_eq!(site.sent(), sent, "{minutes} {is_silent}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_claim_whose_device_was_lost_for_the_whole_wait_is_judged_without_it() {
    let (site, [over, in_force]) = after_a_loss_of_power([15, 60]).await;
    site.device.stop_answering();
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    site.pass(2 * MINUTE).await;
    let open = node.commands.open_claims();
    assert!(open.iter().all(|claim| claim.ending.is_none()), "{open:?}");
    synchronise(&site, &trust);
    // One try to release takes many seconds there.
    site.pass(MINUTE).await;
    let ending = site.look_up(&node, over.id).await;
    assert_eq!(ending.ending.unwrap().cause, EndCause::Expired);
    let now = site.look_up(&node, in_force.id).await;
    assert_eq!(now.hold.unwrap().ends, in_force.hold.as_ref().unwrap().ends);
    assert_eq!(site.sent(), (2, 0));
    site.device.resume_answering();
    site.pass(2 * MINUTE).await;
    assert_over(&site, &node, &over, EndCause::Expired).await;
    assert_in_force(&site, &node, &in_force).await;
    assert_eq!(site.sent(), (2, 1));
}

/// The next start finds them undecided once more, and comes to the same.
#[tokio::test(start_paused = true)]
async fn a_decision_that_the_disk_did_not_take_holds_in_memory_and_is_made_again_by_the_next_start()
{
    let (site, [over, in_force]) = after_a_loss_of_power([15, 60]).await;
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    site.pass(SECOND).await;
    site.take_file_away();
    synchronise(&site, &trust);
    site.pass(3 * SECOND).await;
    let now = site.look_up(&node, over.id).await;
    let expired = ClaimState::Over(EndCause::Expired);
    assert_eq!((now.state, now.is_recorded), (expired, false));
    assert_in_force(&site, &node, &in_force).await;
    assert_eq!(site.sent(), (2, 1));
    node.crash(&site).await;
    site.bring_file_back(None).await;
    let runs =
        "SELECT count(*) FROM points_claim WHERE ends_in_boot = 'first' AND state = 'applied'";
    let undecided: u32 = site
        .wire
        .in_ledger(|ledger| ledger.query_row(runs, [], |row| row.get(0)).unwrap());
    assert_eq!(undecided, 2);
    let node = site.start_node(in_run("second", &trust)).await;
    assert_over(&site, &node, &over, EndCause::Expired).await;
    assert_in_force(&site, &node, &in_force).await;
    assert_eq!(site.sent(), (2, 1));
}

/// The process alone ends, twice: in the wait, after it has looked at the slots, and when every claim is decided.
#[tokio::test(start_paused = true)]
async fn a_restart_of_the_process_goes_on_with_the_wait_and_decides_nothing_a_second_time() {
    let (site, [over, in_force]) = after_a_loss_of_power([15, 60]).await;
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    assert_undecided(&site, &node, &over).await;
    node.crash(&site).await;
    let node = site.start_node(in_run("second", &trust)).await;
    for claim in [&over, &in_force] {
        assert_undecided(&site, &node, claim).await;
    }
    assert_eq!(site.sent(), (2, 0));
    synchronise(&site, &trust);
    site.pass(2 * SECOND).await;
    let first = site.look_up(&node, over.id).await;
    assert_eq!(first.state, ClaimState::Over(EndCause::Expired));
    node.crash(&site).await;
    // By this clock nothing would be left of it.
    site.clock.set_civil(site.date() + 600 * MINUTE);
    let node = site.start_node(in_run("second", &trust)).await;
    assert_eq!(site.look_up(&node, over.id).await, first);
    assert_in_force(&site, &node, &in_force).await;
    assert_eq!(site.sent(), (2, 1));
}

// What is read in a slot counts during the wait as at any other time.

#[tokio::test(start_paused = true)]
async fn what_somebody_else_did_to_the_slot_ends_a_claim_during_the_wait_and_nothing_is_sent() {
    let theirs = PropertyValue::Real(25.0);
    let nothing = PropertyValue::Null;
    for (value, cause) in [
        (theirs, EndCause::ReplacedByAnotherWriter),
        (nothing, EndCause::Lost),
    ] {
        let (site, [claim]) = after_a_loss_of_power([15]).await;
        let (second, trust) = waiting("second");
        let node = site.start_node(second).await;
        site.foreign_write(SETPOINT, 8, value.clone()).await;
        let left = site.slots(SETPOINT).await;
        site.pass(61 * SECOND).await;
        assert_over(&site, &node, &claim, cause).await;
        synchronise(&site, &trust);
        site.pass(MINUTE).await;
        assert_eq!((site.slots(SETPOINT).await, site.sent()), (left, (1, 0)));
    }
}

/// The slot was read at the start, and somebody writes to it after that. The next read is a minute after the first.
#[tokio::test(start_paused = true)]
async fn the_end_of_the_wait_has_no_slot_read_sooner_whose_claim_goes_on() {
    let (site, [claim]) = after_a_loss_of_power([60]).await;
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    site.pass(10 * SECOND).await;
    let theirs = PropertyValue::Real(25.0);
    site.foreign_write(SETPOINT, 8, theirs).await;
    synchronise(&site, &trust);
    site.pass(40 * SECOND).await;
    assert_in_force(&site, &node, &claim).await;
    site.pass(12 * SECOND).await;
    let cause = EndCause::ReplacedByAnotherWriter;
    assert_over(&site, &node, &claim, cause).await;
}

/// The machine lost its power between the commit of the second claim and its write.
#[tokio::test(start_paused = true)]
async fn a_write_that_never_landed_is_found_during_the_wait_and_the_claim_before_it_goes_on_waiting()
 {
    let site = Site::new().await;
    let node = site.start_node(boot("first", true)).await;
    let before = site.claim(&node, set("a", 21.0)).await;
    node.halt(Halt::BeforeWrite);
    tokio::spawn(node.commands.write(set("b", 23.0)));
    site.pass(SECOND).await;
    node.crash(&site).await;
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    site.pass(6 * SECOND).await;
    let rows = site.rows();
    assert_eq!(rows[1][1..], ["over", "failed", "write_not_confirmed"]);
    assert_undecided(&site, &node, &before).await;
    assert_eq!((site.held().await, site.sent()), (Some(21.0), (1, 0)));
    end_the_wait(&trust, false);
    site.pass(2 * SECOND).await;
    assert_over(&site, &node, &before, EndCause::Restarted).await;
    assert_eq!((site.held().await, site.sent()), (None, (1, 1)));
}

// Nobody says that the wait is over, because what looks at the clock hangs. The path stops waiting by itself.

/// Lets time pass until the node has waited for `left` less than it may, if it was started at `began`.
async fn wait_until(site: &Site, began: MonotonicTime, left: Duration) {
    let until = began.saturating_add(LONGEST_WAIT - left);
    let time = until.checked_duration_since(site.now()).unwrap();
    site.pass_quickly(time).await;
}

/// The clock stands still at the last moment of the wait and right after it, while the path goes on.
#[tokio::test(start_paused = true)]
async fn a_wait_whose_end_nobody_tells_is_over_after_ten_minutes_and_not_a_moment_sooner() {
    let moment = Duration::from_nanos(1);
    let (site, claims) = after_a_loss_of_power([15, 60]).await;
    let began = site.now();
    let node = site.start_node(waiting("second").0).await;
    wait_until(&site, began, moment).await;
    sleep(3 * SECOND).await;
    let open = node.commands.open_claims();
    let is_undecided = |claim: &Claim| {
        claim.ending.is_none() && claim.hold.as_ref().unwrap().boot == boot("first", true).id
    };
    assert_eq!((open.len(), site.sent()), (2, (2, 0)));
    assert!(open.iter().all(is_undecided), "{open:?}");
    site.clock.advance(moment);
    sleep(3 * SECOND).await;
    assert_eq!(site.sent(), (2, 2));
    for claim in &claims {
        assert_over(&site, &node, claim, EndCause::Restarted).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_clock_that_is_known_after_nine_minutes_still_decides() {
    let (site, [over, in_force]) = after_a_loss_of_power([15, 60]).await;
    let began = site.now();
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    wait_until(&site, began, MINUTE).await;
    for claim in [&over, &in_force] {
        assert_undecided(&site, &node, claim).await;
    }
    synchronise(&site, &trust);
    site.pass(2 * SECOND).await;
    for _ in 0..2 {
        assert_over(&site, &node, &over, EndCause::Expired).await;
        assert_in_force(&site, &node, &in_force).await;
        assert_eq!(site.sent(), (2, 1));
        // The end of the wait that nobody told would have been here.
        site.pass_quickly(2 * MINUTE).await;
    }
}

/// The clock is 20 minutes fast until the time service sets it, right after another reading of it each round. That is around
/// the last moment of the wait. Either the clock is known then or it is not, for all of them, and never as it was before.
///
/// It is known after one reading and after two, and not after three or more. So the odd numbers of readings and the even
/// ones each meet both, and each are a test. The even ones have the first round too, so that they still meet both when the
/// node reads the clock once less before it decides.
async fn all_are_judged_by_the_right_clock_or_by_none(rounds: &[usize]) {
    let mut in_force = 0;
    for &readings in rounds {
        let (site, claims) = after_a_loss_of_power([60, 60]).await;
        let began = site.now();
        let (second, trust) = waiting("second");
        site.clock.set_civil(site.date() + 2 * OFF);
        let node = site.start_node(second).await;
        wait_until(&site, began, SECOND).await;
        synchronise_after(&site, readings, &trust);
        site.clock.advance(SECOND);
        sleep(3 * SECOND).await;
        assert!(trust.trust().now().is_trusted(), "{readings}");
        if node.commands.open_claims().is_empty() {
            for claim in &claims {
                assert_over(&site, &node, claim, EndCause::Restarted).await;
            }
            assert_eq!(site.sent(), (2, 2), "{readings}");
        } else {
            for claim in &claims {
                assert_in_force(&site, &node, claim).await;
            }
            assert_eq!(site.sent(), (2, 0), "{readings}");
            in_force += 1;
        }
    }
    assert!((1..rounds.len()).contains(&in_force), "{in_force}");
}

#[tokio::test(start_paused = true)]
async fn a_synchronisation_after_an_odd_count_of_readings_judges_all_by_the_right_clock_or_none() {
    all_are_judged_by_the_right_clock_or_by_none(&[1, 3, 5, 7, 9, 11]).await;
}

#[tokio::test(start_paused = true)]
async fn a_synchronisation_after_an_even_count_of_readings_judges_all_by_the_right_clock_or_none() {
    all_are_judged_by_the_right_clock_or_by_none(&[1, 2, 4, 6, 8, 10, 12]).await;
}
