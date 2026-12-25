//! The whole story of one fan, told by the node in this process on a simulated clock.

use std::time::Duration;

use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::{ACTIVE, Instead, Point};
use kelva_runtime::frame::{Answer, HoldCause, NotEvaluated};
use serde_json::Value as Json;

use crate::building::Building;

/// The priority at which another system commands the fan: the controller's own schedule.
const SCHEDULE: u8 = 16;

/// Status flags with the fault flag set, and the others not.
fn fault_flag() -> PropertyValue {
    PropertyValue::BitString {
        unused_bits: 4,
        data: vec![0b0100_0000],
    }
}

fn is_clear(answer: &Answer) -> bool {
    *answer == Answer::Clear
}

fn is_fault(answer: &Answer) -> bool {
    *answer == Answer::Fault
}

fn is_held_for(cause: HoldCause) -> impl Fn(&Answer) -> bool {
    move |answer| matches!(answer, Answer::NotEvaluated(NotEvaluated::InputHeld(held)) if held.cause == cause)
}

/// One line for each event: the time of day of its frame; its session and its run, and why the run began; what the rule
/// said and why; and what is missing before it.
fn timeline(page: &Json) -> Vec<String> {
    let line = |event: &Json| {
        // Such as 2026-12-19T14:30:05.000000Z.
        let at = &event["read_at"].as_str().unwrap()[11..19];
        let (answer, run) = (&event["answer"], &event["run"]);
        let reason = &answer["reason"];
        let mut says = answer["says"].to_string();
        if !reason["code"].is_null() {
            says += &format!(" {}", reason["code"]);
        }
        let held = [&reason["held"], &reason["waiting_for"]];
        if let Some(held) = held.into_iter().find(|held| held.is_object()) {
            says += &format!(" {} {}", held["input"], held["cause"]);
        }
        let (session, number, because) = (&event["session"], &run["number"], &run["began_because"]);
        let missing = &event["missing_before"]["is"];
        let line = format!("{at} {session}.{number} {because}: {says}; missing before: {missing}");
        line.replace('"', "")
    };
    page["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(line)
        .collect()
}

/// Warming, restarted and clear. A fan that does not start, and a restart of the node while it does not: the rule goes on
/// from where it was, and says the fault again in its second frame. The fan proves. The device is lost and comes back. The
/// device says that the fan status is in fault, and then no more. The node is away for longer than a period, and the rule
/// starts fresh.
///
/// Every frame is on time, so each run of the program begins because the node started or the inputs came back, and the
/// story is told the same way every time, to the second. Only the first frame of the first node is due as it starts, and
/// says that the rule is loading when the loader has not made the engine by then.
#[tokio::test(start_paused = true)]
async fn a_fan_that_fails_to_start_and_a_device_that_is_lost_are_told_the_same_way_every_time() {
    let mut building = Building::new().await;
    building.start("first").await;
    building.until_it_says("clear", is_clear).await;

    building.device.hold_fan_status_off().await.unwrap();
    let fan = Point::SupplyFanCommand;
    building
        .device
        .write_slot(fan, SCHEDULE, ACTIVE)
        .await
        .unwrap();
    building.until_it_says("fault", is_fault).await;

    let stopped = building.stop().await;
    assert!(stopped.is_in_order(), "{stopped:#?}");
    drop(stopped);
    // The next instant of the rule is five seconds after its last frame. The device has answered by then.
    building.clock.advance(Duration::from_secs(1));
    let wait = building.start_between_frames("first").await;
    assert_eq!(wait, Duration::from_secs(4));
    building.until_the_first_frame().await;
    building.until_it_says("fault", is_fault).await;

    building.device.release_fan_status().await.unwrap();
    building.until_it_says("clear", is_clear).await;

    building.device.stop_answering();
    let down = is_held_for(HoldCause::Down);
    building.until_it_says("input held: down", down).await;
    building.device.resume_answering();
    building.until_it_says("clear", is_clear).await;

    let status = Point::SupplyFanStatus.object();
    let flags = PropertyIdentifier::STATUS_FLAGS;
    building
        .device
        .answer_with(status, flags, Instead::Value(fault_flag()));
    let device_fault = is_held_for(HoldCause::DeviceFault);
    building
        .until_it_says("input held: device fault", device_fault)
        .await;
    building.device.answer_truly();
    building.until_it_says("clear", is_clear).await;

    let stopped = building.stop().await;
    assert!(stopped.is_in_order(), "{stopped:#?}");
    drop(stopped);
    building.clock.advance(Duration::from_secs(6));
    let wait = building.start_between_frames("first").await;
    assert_eq!(wait, Duration::from_secs(4));
    building.until_the_first_frame().await;
    let cleared = building.until_it_says("clear", is_clear).await;

    let page = building.until_the_last_event_is(cleared, "clear").await;
    let stopped = building.stop().await;
    assert!(stopped.is_in_order(), "{stopped:#?}");
    assert_eq!(page["more"], false);
    // Each line is an event: the time of its frame, the session and the run of the program, why the run began, what the
    // rule said, and what is missing before it. A frame comes each five seconds. The program has to run for 15 seconds
    // before its answer counts, and the fan has to fail to prove for as long before it is a fault.
    let story = [
        // The node starts. The device answers its first read a second later, after the first frame.
        "14:30:00 1.1 load: not_evaluated warming Fan_On_Off_Status__Supply_Fan never_read; missing before: not_known",
        "14:30:05 1.2 inputs_back: not_evaluated restarted; missing before: nothing",
        "14:30:20 1.2 inputs_back: clear; missing before: nothing",
        // The fan is commanded on, and does not prove.
        "14:30:40 1.2 inputs_back: fault; missing before: nothing",
        // The node restarts while the fan does not prove, and is back before the next instant of the rule. So the rule
        // missed nothing and goes on from its last state (the fault-detection note, "Outages"). Its first frame has no
        // answer, because nobody watched the time before it.
        "14:30:45 2.1 restored: not_evaluated restarted; missing before: not_known",
        "14:30:50 2.1 restored: fault; missing before: nothing",
        // The fan proves.
        "14:30:55 2.1 restored: clear; missing before: nothing",
        // The device is lost. Its values are stale 14 seconds after its last answer, before the driver counts it as lost
        // at the end of the third read that it misses. In the first run of a session such an event looks like one that can
        // be the first, so the API does not say that nothing is missing before it.
        "14:31:05 2.1 restored: not_evaluated input_held Fan_On_Off_Status__Supply_Fan stale; missing before: not_known",
        "14:31:10 2.1 restored: not_evaluated input_held Fan_On_Off_Status__Supply_Fan down; missing before: not_known",
        // It answers again.
        "14:31:15 2.2 inputs_back: not_evaluated restarted; missing before: nothing",
        "14:31:30 2.2 inputs_back: clear; missing before: nothing",
        // The device says that the fan status is in fault.
        "14:31:35 2.2 inputs_back: not_evaluated input_held Fan_On_Off_Status__Supply_Fan device_fault; missing before: nothing",
        // It no longer does.
        "14:31:40 2.3 inputs_back: not_evaluated restarted; missing before: nothing",
        "14:31:55 2.3 inputs_back: clear; missing before: nothing",
        // The node is away while an instant of the rule passes. So the rule starts fresh.
        "14:32:05 3.1 load: not_evaluated restarted; missing before: not_known",
        "14:32:20 3.1 load: clear; missing before: nothing",
    ];
    let first = "warming Fan_On_Off_Status__Supply_Fan never_read;";
    let told = timeline(&page).into_iter();
    let told: Vec<_> = told.map(|line| line.replace("loading;", first)).collect();
    assert_eq!(told, story, "{page:#}");
}

/// A node that starts between two instants of the rule and is stopped before the next leaves no event. Another one runs
/// the rule at that instant, 14:30:05. The device has answered by then, so the first run begins there.
///
/// The building works the instant out itself and holds the clock at it, so the story alone does not show where the node
/// has it. The offset that the node stores does.
#[tokio::test(start_paused = true)]
async fn a_node_stopped_before_its_rule_has_run_leaves_no_event_and_the_next_one_begins_with_a_run()
{
    let mut building = Building::new().await;
    building.clock.advance(Duration::from_millis(2_300));
    // This wait and the one below are the building's own, and only set the scene.
    let wait = building.start_between_frames("first").await;
    assert_eq!(wait, Duration::from_millis(2_700));
    let stopped = building.stop().await;
    assert!(stopped.is_in_order(), "{stopped:#?}");
    drop(stopped);

    building.clock.advance(Duration::from_secs(1));
    let wait = building.start_between_frames("first").await;
    assert_eq!(wait, Duration::from_millis(1_700));
    building.until_the_first_frame().await;
    let cleared = building.until_it_says("clear", is_clear).await;
    let page = building.until_the_last_event_is(cleared, "clear").await;
    let stopped = building.stop().await;
    assert!(stopped.is_in_order(), "{stopped:#?}");
    let story = [
        "14:30:05 1.1 load: not_evaluated restarted; missing before: not_known",
        "14:30:20 1.1 load: clear; missing before: nothing",
    ];
    // The loader works in real time, and may not have made the engine when that instant comes.
    let one_frame_later = [
        "14:30:05 1.1 load: not_evaluated loading; missing before: not_known",
        "14:30:10 1.2 load: not_evaluated restarted; missing before: nothing",
        "14:30:25 1.2 load: clear; missing before: nothing",
    ];
    let told = timeline(&page);
    assert!(told == story || told == one_frame_later, "{told:#?}");
    assert!(building.has_stored_the_offset());
}
