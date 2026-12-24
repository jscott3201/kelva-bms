//! The clock of a whole node.

use super::*;
use crate::node::tests::building::{Building, fan, until};
use crate::node::tests::counting::ask;

/// Everything between the kernel and what a person sees of a claim. Its supervisor looks once a second of real time.
#[tokio::test(start_paused = true)]
async fn a_node_whose_clock_is_synchronised_while_it_runs_gives_the_next_claim_an_end_in_civil_time()
 {
    let building = Building::new().await;
    building.system.says(false);
    let node = building.start("first").await;
    let on = json!({"kind": "boolean", "boolean": true});
    let turn_on = || node.api.command(fan(), on.clone());
    let (_, before) = turn_on().await;
    assert_eq!(before["ends"]["at"], Json::Null, "{before}");
    building.system.says(true);
    let journal = Connection::open(building.store()).unwrap();
    let is_told = || {
        let told = "SELECT count(*) FROM base_journal WHERE clock_trusted AND body LIKE '%\"synchronised\"%'";
        journal
            .query_row(told, [], |row| row.get::<_, u32>(0))
            .unwrap()
            == 1
    };
    until("the journal has it", is_told).await;
    let (_, after) = turn_on().await;
    assert!(after["ends"]["at"].is_string(), "{after}");
    let _ = node.node.stop().await;
}

/// The clock of the node stands still from the first step on, so the second one waits for its minute at the stop.
#[tokio::test(start_paused = true)]
async fn what_became_of_the_clock_since_the_last_look_is_told_at_the_stop() {
    let building = Building::new().await;
    building.system.says(true);
    let log = Log::new();
    let node = building.start("first").await;
    building.time.abort();
    let entries = |kind: &str| {
        let bodies =
            format!("SELECT body FROM base_journal WHERE kind = '{kind}' ORDER BY sequence");
        let bodies = ask(&building, &bodies).into_iter();
        let bodies = bodies.map(|body| serde_json::from_str(&body).unwrap());
        bodies.collect::<Vec<Json>>()
    };
    set_by(&building.clock, 10);
    until("the first step has its entry", || {
        entries(STEPPED).len() == 1
    })
    .await;
    set_by(&building.clock, 20);
    let now = building.clock.clock().now().civil();
    assert!(node.node.stop().await.is_in_order());
    assert_eq!(entries(STEPPED).len(), 1);
    let left = "the last steps of the clock have no entry in the journal count=1";
    assert_eq!(log.with(left).len(), 1);
    let [_, last] = &entries(CHANGED)[..] else {
        panic!("the first look has an entry, and the last one")
    };
    let now = now.duration_since(UNIX_EPOCH).unwrap().as_micros();
    assert_eq!(
        last["found_at"]["utc_us"],
        json!(u64::try_from(now).unwrap())
    );
    assert_eq!(last["after"]["reason"], "synchronised");
}

/// The clock of the node goes on only when the test says so. After each step the device is silent for one frame, whose last
/// reading is 7 seconds old at most. It may be 14, so only a loss makes it too old.
#[tokio::test(start_paused = true)]
async fn a_rule_waits_for_new_readings_and_starts_fresh_after_a_step_forward_and_never_after_one_back()
 {
    let (building, node) = Building::with_node().await;
    let count = |kind: &str, those: &str| {
        let entries = format!("SELECT 'one' FROM base_journal WHERE kind = '{kind}' AND {those}");
        ask(&building, &entries).len()
    };
    let steps = || count("node.clock.stepped", "true");
    let events = |those: &str| count("faults.rule.answered", those);
    let held = || events("body ->> 'held_cause' = 'stale'");
    let runs = || events("body ->> 'run_cause' = 'clock_step' AND body ->> 'frame_number' = 0");
    let pass = async |time: Duration| {
        building.clock.advance(time);
        tokio::time::sleep(time).await;
    };
    until("the rule has run", || events("true") > 0).await;
    building.time.abort();
    for (number, by, is_lost) in [(1, -10, false), (2, 10, true)] {
        building.device.resume_answering();
        // A step has its entry at once when the last one is a minute old.
        for passed in 0..600 {
            let point = node.api.get(&format!("/api/v0/points/{}", fan())).await.1;
            let age = point["state"]["age_ms"].as_u64();
            if passed > 120 && age.is_some_and(|age| age <= 1000) {
                break;
            }
            pass(SECOND / 2).await;
        }
        set_by(&building.clock, by);
        until("the step is found", || steps() == number).await;
        building.device.stop_answering();
        for _ in 0..12 {
            pass(SECOND / 2).await;
        }
        // The scan thread looks at the clock once a second of real time. The time of the driver stands still for as long,
        // or the device would count as down.
        let mut tries = 0..if is_lost { 300 } else { 20 };
        while held() == 0 && tries.next().is_some() {
            std::thread::sleep(SECOND / 10);
        }
        assert_eq!((held(), runs()), (usize::from(is_lost), 0), "{by}");
    }
    building.device.resume_answering();
    for _ in 0..3000 {
        if runs() > 0 {
            break;
        }
        std::thread::sleep(SECOND / 100);
        pass(SECOND / 10).await;
    }
    assert_eq!(runs(), 1);
    assert!(node.node.stop().await.is_in_order());
}
