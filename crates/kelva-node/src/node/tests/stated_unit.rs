//! A unit that the node file states, in the whole node: what the API shows of the point, what becomes of a command, and what
//! the next starts make of it.

use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::{Instead, Point as Simulated};
use serde_json::{Value as Json, json};
use tokio::time::sleep;

use super::building::{Building, Running, SECOND, setpoint};

impl Building {
    /// The device says this of the unit of the setpoint from now on. 62 is °C, 64 °F and 95 "no-units".
    fn names_the_unit(&self, code: u32) {
        let object = Simulated::SupplyAirTemperatureSetpoint.object();
        let says = Instead::Value(PropertyValue::Enumerated(code));
        self.device
            .answer_with(object, PropertyIdentifier::UNITS, says);
    }
}

/// How the setpoint stands once the node has read it: its quality, the mark at its value and the last good value.
async fn stands(node: &Running) -> (String, Json, Json) {
    // Long enough for each point to be read again.
    sleep(10 * SECOND).await;
    let (status, answer) = node
        .api
        .get(&format!("/api/v0/points/{}", setpoint()))
        .await;
    assert_eq!(status, 200, "{answer}");
    let state = &answer["state"];
    let quality = state["quality"].as_str().unwrap().to_owned();
    (
        quality,
        state["unit_stated"].clone(),
        state["last_good"].clone(),
    )
}

#[tokio::test(start_paused = true)]
async fn a_stated_unit_holds_over_a_restart_and_is_gone_with_its_key_and_lets_no_command_through() {
    let of_the_setpoint = "unit = \"DEG_C\"\n";
    let ok = |is_stated: bool| ("ok".to_owned(), json!(is_stated), Json::Null);
    let bad = ("bad".to_owned(), Json::Null, Json::Null);
    let mut building = Building::new().await;
    building.names_the_unit(95);
    let node = building.start("first").await;
    assert_eq!(stands(&node).await, bad);
    assert!(node.node.stop().await.is_in_order());

    building.says(&[(of_the_setpoint, "stated_unit = \"DEG_C\"\n")]);
    for boot in ["first", "second"] {
        let node = building.start(boot).await;
        assert_eq!(stands(&node).await, ok(true));
        let unit = json!({"code": "DEG_C", "scale": "absolute"});
        let value = json!({"kind": "number", "number": 21.0, "unit": unit});
        let (status, refused) = node.api.command(setpoint(), value).await;
        let code = &refused["code"];
        assert_eq!((status, code), (409, &json!("device_unit_differs")));
        let held = building.slot(Simulated::SupplyAirTemperatureSetpoint);
        assert_eq!(held.await, None);
        node.until_the_store_has_the_claims().await;
        assert!(node.node.stop().await.is_in_order());
    }

    // The same number in another unit would be a wrong one. Nobody vouches for it any more, and none of before is shown.
    building.says(&[(of_the_setpoint, "unit = \"DEG_F\"\n")]);
    let node = building.start("second").await;
    assert_eq!(stands(&node).await, bad);
    building.names_the_unit(64);
    assert_eq!(stands(&node).await, ok(false));
    assert!(node.node.stop().await.is_in_order());
}
