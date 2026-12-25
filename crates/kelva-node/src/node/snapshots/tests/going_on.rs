//! The next start hands the rule its state. The rule goes on from that when it missed nothing, and else it starts fresh.

use tokio::time::Instant as TokioInstant;

use super::*;
use crate::node::StartFailed;
use crate::node::start::LONGEST_STEP;

/// What the rule said in the second start: why its run began, how many seconds the program had run, and the answer.
const SAID: &str = "SELECT concat_ws(' ', body ->> 'run_cause', (body ->> 'engine_time_ns') / 1000000000, \
                    body ->> 'answer', body ->> 'reason') \
                    FROM base_journal WHERE kind = 'faults.rule.answered' AND start = 2 ORDER BY sequence";

/// The time away counts as one period of five seconds, and the first frame has no answer. The rule had judged before, so its
/// next frame has one.
fn goes_on(ran_for: u64) -> [String; 2] {
    let [first, second] = [ran_for + 5, ran_for + 10];
    [
        format!("restored {first} not_evaluated restarted"),
        format!("restored {second} clear"),
    ]
}

fn starts_fresh(_ran_for: u64) -> [String; 2] {
    ["load 0 not_evaluated restarted", "load 15 clear"].map(str::to_owned)
}

/// How many seconds the program had run at its last frame, by what the stop stored.
fn ran_for(building: &Building) -> u64 {
    let ran = "SELECT CAST(engine_time_ns / 1000000000 AS TEXT) FROM runtime_snapshot";
    ask(building, ran).concat().parse().unwrap()
}

const UNREADABLE: &str =
    "WARN the last state of a fault rule cannot be read, so the rule starts fresh";

#[tokio::test(start_paused = true)]
async fn a_rule_goes_on_from_its_last_state_when_it_missed_nothing_and_starts_fresh_otherwise() {
    let refused = |building: &Building| {
        let entries = "SELECT concat_ws(' ', start, actor_name, subject_kind, body) FROM base_journal \
                       WHERE kind = 'runtime.snapshots.refused'";
        ask(building, entries)
    };
    let one = r#"2 Node node_service {"engine_version":"0.12.0","snapshots":1}"#;
    let nothing: fn(&Building) = |_| ();
    let goes_on: fn(u64) -> [String; 2] = goes_on;
    let of_another_frame: fn(&Building) =
        |it| by_hand(it, "UPDATE runtime_snapshot SET frame_number = 9");
    // What happens while no node runs, whether the clock is trusted, the run of the machine after that, and what comes.
    let cases = [
        (nothing, false, "first", goes_on, None),
        // The one instant at which it could go on is over.
        (
            |it| it.clock.advance(SECOND * 5),
            false,
            "first",
            starts_fresh,
            None,
        ),
        (
            |it| it.clock.advance(SECOND * 3600),
            false,
            "first",
            starts_fresh,
            None,
        ),
        // The machine started again. Only a clock that is trusted can tell how long that took.
        (nothing, true, "second", goes_on, None),
        (nothing, false, "second", starts_fresh, None),
        // Time may be lost.
        (
            |it| set_by(&it.clock, 10),
            false,
            "first",
            starts_fresh,
            None,
        ),
        (
            |it| by_hand(it, "DELETE FROM runtime_snapshot"),
            false,
            "first",
            starts_fresh,
            None,
        ),
        (of_another_frame, false, "first", starts_fresh, None),
        (of_another_version, false, "first", starts_fresh, Some(one)),
    ];
    for (number, (happens, is_trusted, boot, said, entry)) in cases.into_iter().enumerate() {
        let building = Building::new().await;
        building.system.says(is_trusted);
        let building = after_a_stop_in(building).await;
        let said = said(ran_for(&building));
        happens(&building);
        let log = Log::new();
        let mut node = building.start(boot).await;
        assert_eq!(refused(&building), Vec::from_iter(entry), "{number}");
        until_the_rule_judges(&building, &mut node).await;
        until("the store has both events", || {
            ask(&building, SAID).len() == 2
        })
        .await;
        assert_eq!(ask(&building, SAID), said, "{number}");
        assert_eq!(log.with(UNREADABLE), [""; 0], "{number}");
        node.crash().await;
        let node = building.start(boot).await;
        assert_eq!(refused(&building), Vec::from_iter(entry), "{number}");
        assert!(node.node.stop().await.is_in_order());
    }
}

/// The machine started again with a clock that is an hour ahead, and is right and trusted before the first instant of the rule.
#[tokio::test(start_paused = true)]
async fn what_an_untrusted_clock_says_at_the_start_rules_no_state_out() {
    let building = Building::new().await;
    building.system.says(true);
    let building = after_a_stop_in(building).await;
    let said = goes_on(ran_for(&building));
    building.system.says(false);
    set_by(&building.clock, 3600);
    let mut node = building.start("second").await;
    set_by(&building.clock, -3600);
    building.system.says(true);
    // The node looks once a second.
    let looker = node.node.parts.supervisor.looker();
    assert!(looker.look_after(SECOND, &building.clock, &building.exits));
    until_the_rule_judges(&building, &mut node).await;
    until("the store has both events", || {
        ask(&building, SAID).len() == 2
    })
    .await;
    assert_eq!(ask(&building, SAID), said);
    node.crash().await;
}

/// The start goes on, and the claims from before are released as ever.
#[tokio::test(start_paused = true)]
async fn a_rule_whose_state_the_disk_does_not_give_starts_fresh_and_the_log_says_why() {
    let building = after_a_stop().await;
    building.break_table("runtime_snapshot");
    let log = Log::new();
    let mut node = building.start("first").await;
    let lines = log.with(UNREADABLE);
    let [line] = &lines[..] else {
        panic!("{lines:?}");
    };
    let why = "cause=the node store: database disk image is malformed";
    assert!(
        line.contains("rule=\"AHU-0039\"") && line.ends_with(why),
        "{line}"
    );
    until_the_rule_judges(&building, &mut node).await;
    until("the store has both events", || {
        ask(&building, SAID).len() == 2
    })
    .await;
    assert_eq!(ask(&building, SAID), starts_fresh(0));
    node.crash().await;
}

/// The disk hangs, and the step of the start has its limit.
#[tokio::test(start_paused = true)]
async fn a_disk_that_does_not_say_what_it_has_of_a_rule_fails_the_start_after_the_time_of_a_step() {
    let building = after_a_stop().await;
    let store = Store::open(&building.store()).unwrap();
    let (lets_go, held) = channel::<()>();
    let held = Mutex::new(held);
    store.put_in(At::TheReading, move || {
        let _ = held.lock().unwrap().recv();
    });
    let bound = bound(&building);
    let began = TokioInstant::now();
    let this = this_start(2, &boot("first"));
    let equipment = building.configuration().equipment();
    let look = look_for(&store, &bound, equipment, this);
    let mut look = pin!(look);
    // A thread that hangs keeps Tokio's clock from going on by itself.
    let failed = loop {
        select! {
            biased;
            found = &mut look => break found.unwrap_err(),
            () = advance(SECOND / 2) => {}
        }
    };
    assert!(
        matches!(failed, StartFailed::NoAnswer(Part::Scan)),
        "{failed:?}"
    );
    assert!(began.elapsed() >= LONGEST_STEP);
    drop(lets_go);
}
