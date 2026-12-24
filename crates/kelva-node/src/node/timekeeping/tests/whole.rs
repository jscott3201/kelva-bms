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

/// The clock of the node goes on only when the test says so, and no frame comes before the step is found. Then the device is
/// silent for one frame, and the reading from before the step is still fresh enough for any other rule.
#[tokio::test(start_paused = true)]
async fn a_rule_waits_for_new_readings_and_starts_fresh_after_a_step_forward_and_never_after_one_back()
 {
    let (building, node) = Building::with_node().await;
    building.time.abort();
    let count = |rows: &str| ask(&building, &format!("SELECT 'one' FROM {rows}")).len();
    let steps = || count("base_journal WHERE kind = 'node.clock.stepped'");
    let runs = || count("faults_event WHERE run_cause = 'clock_step' AND frame_number = 0");
    let passes = async |time: Duration| {
        for _ in 0..time.as_millis() / 100 {
            building.clock.advance(SECOND / 10);
            std::thread::sleep(Duration::from_millis(1));
            tokio::time::sleep(SECOND / 10).await;
        }
    };
    set_by(&building.clock, 10);
    until("the step forward is found", || steps() == 1).await;
    building.device.stop_answering();
    passes(6 * SECOND).await;
    assert_eq!(runs(), 0);
    building.device.resume_answering();
    // The driver asks a device that was silent less often.
    for _ in 0..300 {
        if runs() > 0 {
            break;
        }
        passes(SECOND).await;
    }
    assert_eq!(runs(), 1);
    set_by(&building.clock, -10);
    // Its entry waits for the minute of the first one.
    passes(61 * SECOND).await;
    until("the step back is found", || steps() == 2).await;
    passes(10 * SECOND).await;
    assert_eq!(runs(), 1);
    assert!(node.node.stop().await.is_in_order());
}
