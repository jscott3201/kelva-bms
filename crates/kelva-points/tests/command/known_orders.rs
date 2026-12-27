//! Orders of events that broke something once, in the node or in a check of these tests.
//! [`any_order`](crate::any_order) finds such an order by chance. Here each happens in every run.

use std::time::Duration;

use crate::any_order::{Answers, Ask, Event, all_goes_well};
use crate::support::SECOND;
use crate::wire::Fate;

/// Somebody else writes right after the node, and its first read takes that for what the device made of its own
/// value. So it releases it, whether it could store what it read or not.
#[tokio::test(start_paused = true)]
async fn what_the_first_read_found_counts_also_while_the_disk_fails() {
    let write = |degrees| Event::Write {
        ask: Ask::Degrees(degrees),
        lasts: 5,
    };
    let read_back_is_lost = || Event::Writes(Fate::ReadBackLost, Fate::Arrives);
    let a_moment = || Event::Pass(Duration::from_millis(100));
    let foreign = || Event::Foreign(Ask::Degrees(26));
    all_goes_well(vec![
        read_back_is_lost(),
        write(18),
        a_moment(),
        foreign(),
        Event::Disk(false),
        Event::Pass(Duration::from_millis(4200)),
    ])
    .await;
    all_goes_well(vec![
        write(18),
        write(24),
        write(24),
        read_back_is_lost(),
        write(18),
        a_moment(),
        Event::Disk(false),
        foreign(),
        Event::Pass(5 * SECOND),
    ])
    .await;
}

/// The first release waits for the write to the other point. By then its claim is over, and so it is for the two
/// that follow. The node answers the first and reads a slot, then answers the other two together and reads again.
#[tokio::test(start_paused = true)]
async fn a_release_of_a_claim_that_is_over_takes_no_turn() {
    let write = |ask| Event::Write { ask, lasts: 5 };
    all_goes_well(vec![
        write(Ask::Fan(false)),
        Event::Device(Answers::Never),
        write(Ask::Degrees(18)),
        Event::Pass(Duration::from_millis(3100)),
        Event::Release(0),
        Event::Pass(6 * SECOND),
        Event::Release(0),
        Event::Release(0),
    ])
    .await;
}

/// Both claims are to end, and no try gets an answer from the device. When a call begins, one caller was just told
/// of the first try. The other asks during that call, and is told before the next one that the end is decided
/// already. So each of the two calls finds a release that is answered, and none of them waits for both.
#[tokio::test(start_paused = true)]
async fn a_release_of_a_claim_that_is_ending_already_takes_no_turn() {
    let write = |ask| Event::Write { ask, lasts: 60 };
    all_goes_well(vec![
        write(Ask::Fan(true)),
        Event::Pass(SECOND),
        write(Ask::Degrees(18)),
        Event::Pass(SECOND),
        Event::Device(Answers::Never),
        Event::Release(0),
        Event::Pass(SECOND),
        Event::Release(1),
        Event::Disk(false),
        Event::Pass(11 * SECOND),
        Event::Release(0),
        Event::Pass(5 * SECOND),
    ])
    .await;
}
