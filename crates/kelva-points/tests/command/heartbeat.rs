//! What a look at the heartbeat of the command path sees: it goes on while there is nothing to do and while the driver
//! takes its time, and not when an order never comes back.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use kelva_base::clock::{Clock, SimulatedClock};
use kelva_base::store::Store;
use kelva_base::supervision::{ChildSpec, Heartbeat, Pulse, ROUND};
use kelva_points::command::{
    ClaimState, CommandPath, CommandSettings, NodeCommands, Outcome, WriteRequest,
};
use kelva_points::point::Point;
use rusqlite::Connection;
use tokio::task::yield_now;
use tokio::time::sleep;

use crate::slow_disk::{COUNT, Slots};
use crate::support::{Folder, SECOND, boot, end_of, id, set, setpoint, settings};

/// A path that runs on a device which `takes` so long for each call, and may take `at_most`.
fn open(folder: &Folder, takes: Duration, at_most: Duration) -> (NodeCommands, Pulse) {
    open_on(folder, Slots::slow(takes, at_most), Clock::system())
}

fn open_on(folder: &Folder, slots: Slots, clock: Clock) -> (NodeCommands, Pulse) {
    let store = Store::open(&folder.file()).unwrap();
    let device = Box::new(slots);
    let points = (1..=COUNT).map(|number| Point {
        id: id(number),
        ..setpoint()
    });
    let settings = CommandSettings {
        allowed: points.collect(),
        ..settings(boot("first", false))
    };
    let heartbeat = Heartbeat::default();
    let pulse = heartbeat.pulse();
    let opened = CommandPath::open(settings, device, &store, clock, heartbeat);
    let (path, commands) = opened.unwrap();
    tokio::spawn(async move { path.run().await });
    (commands, pulse)
}

/// The silence at a look each second in the next `time`.
async fn silences(pulse: &mut Pulse, time: Duration) -> Vec<Duration> {
    let mut seen = Vec::new();
    for _ in 0..time.as_secs() {
        sleep(SECOND).await;
        seen.push(pulse.look(SECOND));
    }
    seen
}

#[tokio::test(start_paused = true)]
async fn a_path_that_nobody_asks_for_anything_marks_all_the_time() {
    let folder = Folder::new();
    let (commands, mut pulse) = open(&folder, Duration::ZERO, SECOND);
    let claim = commands.write(set("a", 21.0)).await;
    assert_eq!(claim.outcome, Outcome::Applied);
    let longest = silences(&mut pulse, 3600 * SECOND).await.into_iter().max();
    assert!(longest <= Some(ROUND), "{longest:?}");
}

#[tokio::test(start_paused = true)]
async fn a_slow_device_that_keeps_to_its_limit_leaves_no_silence() {
    for takes in [9, 15, 60] {
        let folder = Folder::new();
        let (commands, mut pulse) = open(&folder, takes * SECOND, 61 * SECOND);
        let asks = commands.clone();
        let written = tokio::spawn(async move { asks.write(set("a", 21.0)).await });
        let longest = silences(&mut pulse, 150 * SECOND).await.into_iter().max();
        assert!(longest <= Some(ROUND), "{longest:?} at {takes}");
        let answer = written.await.unwrap();
        assert_eq!(answer.outcome, Outcome::Applied);

        let claim = answer.claim.unwrap().id;
        let released = tokio::spawn(async move { commands.release(end_of(claim)).await });
        let longest = silences(&mut pulse, 150 * SECOND).await.into_iter().max();
        assert!(longest <= Some(ROUND), "{longest:?} at {takes}");
        let released = released.await.unwrap().unwrap();
        assert!(matches!(released.state, ClaimState::Over { .. }));
    }
}

/// Forty calls of fourteen seconds each take more than nine minutes together, and none of them outlives its limit.
#[tokio::test(start_paused = true)]
async fn an_order_of_many_calls_to_a_slow_device_leaves_no_silence() {
    let folder = Folder::new();
    let mut slots = Slots::slow(14 * SECOND, 15 * SECOND);
    slots.more_calls = 39;
    let (commands, mut pulse) = open_on(&folder, slots, Clock::system());
    let written = tokio::spawn(async move { commands.write(set("a", 21.0)).await });
    // The slot is read first, which has as many calls.
    let time = 2 * 40 * 14 * SECOND + 10 * SECOND;
    let longest = silences(&mut pulse, time).await.into_iter().max();
    assert!(longest <= Some(2 * ROUND), "{longest:?}");
    assert_eq!(written.await.unwrap().outcome, Outcome::Applied);
}

/// How many seconds it takes until the path of a write to `slots` counts as stalled.
async fn stalls_after(slots: Slots) -> u64 {
    let folder = Folder::new();
    let (commands, mut pulse) = open_on(&folder, slots, Clock::system());
    let written = tokio::spawn(async move { commands.write(set("a", 21.0)).await });
    let stalls = ChildSpec::core(SECOND).stall_limit;
    let silences = silences(&mut pulse, 100 * SECOND).await;
    let mut after = (1..).zip(&silences);
    let after = after.find(|(_, silence)| **silence >= stalls);
    assert!(!written.is_finished());
    after.unwrap_or_else(|| panic!("{silences:?}")).0
}

#[tokio::test(start_paused = true)]
async fn a_call_that_never_comes_back_shows_when_its_limit_and_the_stall_limit_are_over() {
    let after = stalls_after(Slots::slow(Duration::MAX, 15 * SECOND)).await;
    assert!((23..=25).contains(&after), "{after}");
}

/// The calls came back, each in time. The driver hangs after them, and the limit of a call says nothing of that.
#[tokio::test(start_paused = true)]
async fn an_order_that_hangs_between_two_calls_shows_when_the_stall_limit_is_over() {
    let mut slots = Slots::slow(4 * SECOND, 60 * SECOND);
    (slots.more_calls, slots.hangs) = (2, Duration::MAX);
    let after = stalls_after(slots).await;
    assert!((21..=24).contains(&after), "{after}");
}

/// From here on each change of a claim takes a hundredth of a second or so, and far longer on a busy machine.
const SLOW: &str = "\
    CREATE VIEW a_while AS WITH RECURSIVE number (x) AS \
        (SELECT 1 UNION ALL SELECT x + 1 FROM number LIMIT 50000) \
        SELECT count(*) AS all_of_them FROM number; \
    CREATE TRIGGER changed AFTER UPDATE ON points_claim BEGIN SELECT all_of_them FROM a_while; END";

/// Three callers release one claim after another. The first of them waits for the device. Each of the others asks again
/// while the release of the other one is stored, so the path stores one after the other and asks the device for nothing
/// meanwhile. It marks after each, before the next one is taken.
///
/// Tokio's clock stands still while a call to the disk runs. So the path waits for each call, however slow the machine is,
/// and does not give one up after a second. The clock of the node stands still all the time: the releases would go on
/// without the disk once they had waited for it for a second together.
#[tokio::test(start_paused = true)]
async fn releases_that_keep_coming_on_a_slow_disk_leave_no_silence() {
    let folder = Folder::new();
    let clock = SimulatedClock::starting_at(UNIX_EPOCH).clock();
    let mut slots = Slots::slow(Duration::ZERO, SECOND);
    slots.clock = Some(clock.clone());
    let (commands, mut pulse) = open_on(&folder, slots, clock);
    let mut claims = Vec::new();
    for number in 1..=COUNT {
        let request = WriteRequest {
            point: id(number),
            ..set(&format!("key-{number}"), 21.0)
        };
        let answer = commands.write(request).await;
        assert_eq!(answer.outcome, Outcome::Applied);
        claims.push(answer.claim.unwrap().id);
    }
    let other = Connection::open(folder.file()).unwrap();
    other.execute_batch(SLOW).unwrap();

    let claims = Arc::new(Mutex::new(claims));
    let next = |claims: &Mutex<Vec<_>>| claims.lock().unwrap().pop();
    let caller = || {
        let (claims, commands) = (Arc::clone(&claims), commands.clone());
        tokio::spawn(async move {
            while let Some(claim) = next(&claims) {
                commands.release(end_of(claim)).await.unwrap();
            }
        })
    };
    // A try to release a claim is stored as well, and is no answer to a caller.
    let being_stored = || {
        let claims = commands.open_claims().into_iter();
        let decided = claims.filter(|claim| !claim.is_recorded && claim.release_tries == 0);
        decided.map(|claim| claim.id).collect::<Vec<_>>()
    };
    let mut callers = vec![caller(), caller()];
    let (mut before, mut in_a_row) = (Vec::new(), 0);
    let began = Instant::now();
    while callers.iter().any(|caller| !caller.is_finished()) {
        assert!(began.elapsed() < 60 * SECOND);
        // The path runs on this thread too, and lets go of it only while it waits.
        yield_now().await;
        let now = being_stored();
        if now == before {
            continue;
        }
        let has_marked = pulse.look(SECOND).is_zero();
        if !before.is_empty() {
            assert!(has_marked, "no mark after {before:?} and before {now:?}");
            in_a_row += u32::from(!now.is_empty());
        } else if callers.len() == 2 {
            callers.push(caller());
        }
        before = now;
    }
    for caller in callers {
        caller.await.unwrap();
    }
    assert!(in_a_row > 0, "each of them was stored in a turn of its own");
}
