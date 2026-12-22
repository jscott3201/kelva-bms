//! What a look at the heartbeat of the command path sees: it goes on while there is nothing to do and while the driver
//! takes its time, and not when an order never comes back.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kelva_base::clock::Clock;
use kelva_base::store::Store;
use kelva_base::supervision::{ChildSpec, Heartbeat, Pulse, ROUND};
use kelva_points::command::{
    ClaimState, CommandPath, CommandSettings, Commands, Outcome, WriteRequest,
};
use kelva_points::point::Point;
use rusqlite::Connection;
use tokio::time::sleep;

use crate::slow_disk::{COUNT, Slots};
use crate::support::{Folder, SECOND, boot, end_of, id, set, setpoint, settings};

/// A path that runs on a device whose orders take `takes`, and may take `at_most`.
fn open(folder: &Folder, takes: Duration, at_most: Duration) -> (Commands, Pulse) {
    let store = Store::open(&folder.file()).unwrap();
    let device = Box::new(Slots::slow(takes, at_most));
    let points = (1..=COUNT).map(|number| Point {
        id: id(number),
        ..setpoint()
    });
    let settings = CommandSettings {
        allowed: points.collect(),
        ..settings(boot("first", false))
    };
    let clock = Clock::system();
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

#[tokio::test(start_paused = true)]
async fn an_order_that_never_comes_back_shows_when_its_limit_and_the_stall_limit_are_over() {
    let folder = Folder::new();
    let limit = 15 * SECOND;
    let (commands, mut pulse) = open(&folder, Duration::MAX, limit);
    let written = tokio::spawn(async move { commands.write(set("a", 21.0)).await });
    let stalls = ChildSpec::core(SECOND).stall_limit;
    let silences = silences(&mut pulse, limit + 2 * stalls).await;
    let after = (1..)
        .zip(&silences)
        .find(|(_, silence)| **silence >= stalls);
    let (after, _) = after.unwrap_or_else(|| panic!("{silences:?}"));
    let expected = (limit + stalls).as_secs()..=(limit + stalls + ROUND).as_secs();
    assert!(expected.contains(&after), "{after}");
    assert!(!written.is_finished());
}

/// From here on each change of a claim takes a tenth of a second or so.
const SLOW: &str = "\
    CREATE VIEW a_while AS WITH RECURSIVE number (x) AS \
        (SELECT 1 UNION ALL SELECT x + 1 FROM number LIMIT 500000) \
        SELECT count(*) AS all_of_them FROM number; \
    CREATE TRIGGER changed AFTER UPDATE ON points_claim BEGIN SELECT all_of_them FROM a_while; END";

/// Three callers release one claim after another. The first of them waits for the device. Each of the others asks again
/// while the release of the other one is stored, so the path stores one after the other and asks the device for nothing
/// meanwhile.
#[tokio::test]
async fn releases_that_keep_coming_on_a_slow_disk_leave_no_silence() {
    let folder = Folder::new();
    let (commands, mut pulse) = open(&folder, Duration::ZERO, SECOND);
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
    let _ = pulse.look(Duration::ZERO);
    let began = Instant::now();
    let mut callers = vec![caller(), caller()];
    while commands.open_claims().iter().all(|claim| claim.is_recorded) {
        assert!(began.elapsed() < 10 * SECOND);
        sleep(SECOND / 1000).await;
    }
    callers.push(caller());
    let (mut looked, mut longest) = (began, Duration::ZERO);
    while callers.iter().any(|caller| !caller.is_finished()) {
        sleep(SECOND / 200).await;
        let now = Instant::now();
        longest = longest.max(pulse.look(now - looked));
        looked = now;
    }
    for caller in callers {
        caller.await.unwrap();
    }
    // Each of them is stored by itself, but for the first two.
    let took = began.elapsed();
    assert!(longest < took / 2, "{longest:?} of {took:?}");
}
