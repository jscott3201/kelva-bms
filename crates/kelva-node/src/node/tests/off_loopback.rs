//! A device that is not on the loopback interface: what the log says, and what a stop leaves. The node writes nothing
//! there until v0.6 Command closes. AIO-526 lifts that, and this file goes with it.

use kelva_bench_device::Point as Simulated;
use serde_json::json;
use tokio::time::{Instant, sleep};

use super::building::{Building, Log, ON, SECOND, fan, left};

const FAN: Simulated = Simulated::SupplyFanCommand;

/// The link is in memory, and no machine has the address (RFC 5737).
fn move_away(building: &Building) {
    building
        .link
        .move_device("192.0.2.2:47808".parse().unwrap());
}

#[tokio::test(start_paused = true)]
async fn a_refused_write_has_one_line_with_its_ids_and_its_rule_and_no_word_of_a_person() {
    let building = Building::new().await;
    move_away(&building);
    let log = Log::new();
    let node = building.start("first").await;
    let on = json!({"kind": "boolean", "boolean": true});
    let (status, problem) = node.api.command(fan(), on).await;
    assert_eq!((status, &problem["code"]), (403, &json!("not_on_loopback")));
    let claim = problem["claim"]["id"].as_str().unwrap();
    let device = building.configuration().network().device.id;
    let line = format!(
        "INFO a write is refused claim={claim} point={} device={device} rule=\"not_on_loopback\"",
        fan()
    );
    assert_eq!(log.with("a write is refused"), [line]);
    for words in ["Ada", "Filter change", "192.0.2.2"] {
        assert_eq!(log.with(words), [""; 0]);
    }
    // No claim was open at the start, so nothing is said of any.
    assert_eq!(log.with("cannot end"), [""; 0]);
    assert_eq!(building.slot(FAN).await, None);
    let _ = node.node.stop().await;
}

/// The node crashes with a value on the fan, and the file names another address after that.
#[tokio::test(start_paused = true)]
async fn a_claim_whose_device_is_off_loopback_is_named_at_the_start_and_left_by_the_stop() {
    let (building, node) = Building::with_node().await;
    let claim = node.turn_on_the_fan().await;
    node.crash().await;
    assert_eq!(building.slot(FAN).await, Some(ON));

    move_away(&building);
    let log = Log::new();
    let node = building.start("first").await;
    sleep(120 * SECOND).await;
    let line = format!(
        "WARN a claim cannot end, because its device is not on the loopback interface; give the device its \
         loopback address back, or release the value on it by hand \
         claim={claim} point={}",
        fan()
    );
    assert_eq!(log.with("cannot end"), [line]);
    let begun = Instant::now();
    let stopped = node.node.stop().await;
    // It waits as for any device that answers and lets go of nothing.
    assert!(begun.elapsed() < 30 * SECOND, "{:?}", begun.elapsed());
    let [left] = left(&stopped) else {
        panic!("{stopped:?}");
    };
    assert_eq!((left.claim.to_string(), left.is_recorded), (claim, true));
    assert!(!stopped.is_in_order());
    assert_eq!(log.with("a claim is not released").len(), 1);
    assert_eq!(building.slot(FAN).await, Some(ON));
    assert_eq!(building.ledger(), ["ending released kelva-node -"]);
    drop(stopped);

    building
        .link
        .move_device("127.0.0.2:47808".parse().unwrap());
    let node = building.start("first").await;
    building.until_slot(FAN, None).await;
    assert_eq!(log.with("cannot end").len(), 1);
    let stopped = node.node.stop().await;
    assert!(stopped.is_in_order(), "{stopped:?}");
}
