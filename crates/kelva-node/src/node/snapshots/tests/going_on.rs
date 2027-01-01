//! The next start hands the rule its state. The rule goes on from that when it missed nothing, and else it starts fresh.

use std::sync::Arc;

use kelva_base::id::kind;
use kelva_bench_device::{DeviceOptions, SimulatedDevice};
use kelva_model::section::Section;
use tokio::time::Instant as TokioInstant;

use super::*;
use crate::configuration::{Wanted, rows_of, time_zone_row};
use crate::node::StartFailed;
use crate::node::start::LONGEST_STEP;
use crate::node::supervisor::tests::alone;
use crate::node::tests::building::{DEVICE, fan, id, on_each_line};
use crate::node::tests::publishing::leave_no_site_revision;
use crate::node::tests::site_store::SiteStore;

/// What the rule said in the second start: why its run began, how many seconds the program had run, and the answer.
const SAID: &str = "SELECT concat_ws(' ', body ->> 'run_cause', (body ->> 'engine_time_ns') / 1000000000, \
                    body ->> 'answer', body ->> 'reason') \
                    FROM base_journal WHERE kind = 'faults.rule.answered' AND start = 2 ORDER BY sequence";

/// What the events of the second start say became of the stored state, and for how many seconds the rule was away.
const BECAME: &str = "SELECT concat_ws(' ', body ->> 'stored_state', (body ->> 'stored_state_gap_ns') / 1000000000) \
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
    // What happens while no node runs, whether the clock is trusted, the run of the machine after that, what comes, and what
    // the events say became of the state.
    let cases = [
        (nothing, false, "first", goes_on, "restored 5", None),
        // The one instant at which it could go on is over.
        (
            |it| it.clock.advance(SECOND * 5),
            false,
            "first",
            starts_fresh,
            "gap_too_long 10",
            None,
        ),
        (
            |it| it.clock.advance(SECOND * 3600),
            false,
            "first",
            starts_fresh,
            "gap_too_long 3605",
            None,
        ),
        // The machine started again. Only a clock that is trusted can tell how long that took.
        (nothing, true, "second", goes_on, "restored 5", None),
        (nothing, false, "second", starts_fresh, "gap_unknown", None),
        // Time may be lost.
        (
            |it| set_by(&it.clock, 10),
            false,
            "first",
            starts_fresh,
            "gap_unknown",
            None,
        ),
        (
            |it| by_hand(it, "DELETE FROM runtime_snapshot"),
            false,
            "first",
            starts_fresh,
            "no_snapshot",
            None,
        ),
        (
            of_another_frame,
            false,
            "first",
            starts_fresh,
            "damaged",
            None,
        ),
        (
            of_another_version,
            false,
            "first",
            starts_fresh,
            "other_engine_version",
            Some(one),
        ),
    ];
    for (number, (happens, is_trusted, boot, said, became, entry)) in cases.into_iter().enumerate()
    {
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
        assert_eq!(ask(&building, BECAME), [became, became], "{number}");
        assert_eq!(log.with(UNREADABLE), [""; 0], "{number}");
        node.crash().await;
        let node = building.start(boot).await;
        assert_eq!(refused(&building), Vec::from_iter(entry), "{number}");
        assert!(node.node.stop().await.is_in_order());
    }
}

/// Somebody edits the file while the node is stopped, and every point keeps its id. The device has all that the new file asks
/// for but a binary value, so the rule cannot judge with that.
#[tokio::test(start_paused = true)]
async fn a_rule_goes_on_with_a_new_address_or_name_and_starts_fresh_when_a_point_is_bound_to_another_thing()
 {
    let network = id::<kind::Network>;
    let (own, another) = (network(1).to_string(), network(2).to_string());
    let instance = format!("instance = {DEVICE}\naddress");
    let object = |object_type, instance| format!("\"{object_type}\"\nobject_instance = {instance}");
    let status = object("binary-input", 1);
    let cases = [
        ("name", "Supply fan status", "Proof of the fan", true),
        ("address", "", "", true),
        ("object", &status, &object("binary-input", 2), false),
        ("type", &status, &object("binary-value", 1), false),
        ("device", &instance, "instance = 77\naddress", false),
        ("network", &own, &another, false),
    ];
    for (what, old, new, is_the_same) in cases {
        let mut building = after_a_stop().await;
        let (ran_for, file) = (ran_for(&building), building.file());
        if what == "address" {
            let elsewhere = "127.0.0.3:47808".parse().unwrap();
            building.link.move_device(elsewhere);
        } else {
            building.edits.push((old.to_owned(), new.to_owned()));
        }
        assert_ne!(building.file(), file, "{what}");
        if what == "device" {
            let (instance, clock) = (77, None);
            let options = DeviceOptions { instance, clock };
            let other = SimulatedDevice::start_on(&building.link, options).await;
            let first = std::mem::replace(&mut building.device, other.unwrap());
            first.stop().await.unwrap();
        }
        let store = Store::open(&building.store()).unwrap();
        let equipment = building.configuration().site().equipment();
        let this = this_start(2, &boot("first"));
        let (nobody, bound) = (alone(building.clock.clock()), bound(&building));
        let found = look_for(&nobody, &store, &bound, equipment, this).await;
        let found = format!("{:?}", found.unwrap());
        let is_other = found.contains("Err(OtherInstance)");
        let is_good = found.contains("snapshot: Ok(");
        assert_eq!([is_other, is_good], [!is_the_same, is_the_same], "{found}");
        if what == "type" {
            continue;
        }
        let mut node = building.start("first").await;
        until_the_rule_judges(&building, &mut node).await;
        until("the store has both events", || {
            ask(&building, SAID).len() == 2
        })
        .await;
        let said = [starts_fresh, goes_on][usize::from(is_the_same)];
        assert_eq!(ask(&building, SAID), said(ran_for), "{what}");
        let became = ["other_instance", "restored 5"][usize::from(is_the_same)];
        assert_eq!(ask(&building, BECAME), [became, became], "{what}");
        drop(store);
        node.crash().await;
    }
}

/// The build before has stored no site revision, and its rule ran by the file.
#[tokio::test(start_paused = true)]
async fn a_rule_goes_on_after_an_update_from_a_build_that_had_no_site_revisions() {
    let building = after_a_stop().await;
    leave_no_site_revision(&building);
    assert_the_rule_goes_on_by_the_file(&building, None).await;
}

/// A start that ran by the head that it finds would have another object behind the status and lose the state of the rule, and
/// it would hear nothing of the device. The file names no time zone, so that one stays.
#[tokio::test(start_paused = true)]
async fn a_head_that_says_another_site_than_the_file_is_replaced_before_the_rule_goes_on() {
    let mut building = after_a_stop().await;
    let address = |of: String| format!("address = \"{of}\"\n\n[[points]]\nid = \"{}\"", fan());
    let own = address(building.link.device_address().to_string());
    let zone = "[site]\ntime_zone = \"Asia/Tokyo\"\n\n[network]";
    building.edits = [
        (
            "binary-input\"\nobject_instance = 1",
            "binary-input\"\nobject_instance = 2",
        ),
        ("Supply fan status", "Proof of the fan"),
        (&own, &address("127.0.0.9:47808".to_owned())),
        ("[network]", zone),
    ]
    .map(|(old, new)| (old.to_owned(), new.to_owned()))
    .to_vec();
    let of_the_head = building.configuration();
    building.edits.clear();
    let mut store = SiteStore::at(&building.store());
    let wanted = Wanted::of(&of_the_head, store.head(&Section::ALL), None).unwrap();
    let planned = store.plan(&wanted.difference);
    store.publish(&planned, of_the_head.file());
    assert_eq!(*store.head(&Section::ALL).rows(), wanted.rows);
    assert_the_rule_goes_on_by_the_file(&building, Some("Asia/Tokyo")).await;
}

/// Asserts that the next start makes the head say the site of the file and this time zone, and that the rule goes on from its
/// last state with the binding that the store has.
async fn assert_the_rule_goes_on_by_the_file(building: &Building, zone: Option<&str>) {
    let mut expected = rows_of(building.configuration().site()).unwrap();
    if let Some(zone) = zone {
        let row = serde_json::json!({ "value": zone });
        expected.insert(time_zone_row(), row.as_object().unwrap().clone());
    }
    let said = goes_on(ran_for(building));
    let log = Log::new();
    let mut node = building.start("first").await;
    let of_the_site = format!(
        "the site has its time zone zone={} ",
        zone.unwrap_or("Etc/UTC")
    );
    assert_eq!(log.with(&of_the_site).len(), 1);
    until_the_rule_judges(building, &mut node).await;
    until("the store has both events", || {
        ask(building, SAID).len() == 2
    })
    .await;
    assert_eq!(ask(building, SAID), said);
    assert!(node.node.stop().await.is_in_order());
    let bindings = "SELECT count(*) || '' FROM runtime_binding";
    assert_eq!(ask(building, bindings), ["1"]);
    let head = SiteStore::at(&building.store()).head(&Section::ALL);
    assert_eq!(*head.rows(), expected);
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
    drop(looker);
    node.crash().await;
}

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
    assert_eq!(ask(&building, BECAME), ["damaged", "damaged"]);
    node.crash().await;
}

/// Somebody takes the files of the store away before the start comes to the rule.
#[tokio::test(start_paused = true)]
async fn a_store_that_does_not_open_any_more_gives_no_state_and_the_log_says_why() {
    let building = after_a_stop().await;
    let store = Store::open(&building.store()).unwrap();
    building.take_store_away();
    let (log, bound) = (Log::new(), bound(&building));
    let this = this_start(2, &boot("first"));
    let equipment = building.configuration().site().equipment();
    let nobody = alone(building.clock.clock());
    let found = look_for(&nobody, &store, &bound, equipment, this).await;
    let found = found.unwrap();
    assert_eq!(found.store_error(), Some(&StoreError::Gone));
    let cause = format!("cause={}", StoreError::Gone);
    assert!(matches!(&log.with(UNREADABLE)[..], [line] if line.ends_with(&cause)));
}

/// The machine started again, so nothing can tell how long the claim from before may go on. Whoever has it released does
/// not wait for the rule.
#[tokio::test(start_paused = true)]
async fn the_claims_from_before_are_released_while_the_disk_does_not_give_the_state_of_a_rule() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    node.crash().await;
    assert_eq!(building.slot(FAN).await, Some(ON));

    // The node opens this same one. The next that is read after this line is the state of the rule.
    let store = Store::open(&building.store()).unwrap();
    let (comes, came) = channel();
    let (lets_go, held) = channel::<()>();
    let hangs = Mutex::new(Some((comes, held)));
    let hangs = Arc::new(move || {
        let once = hangs.lock().unwrap().take();
        if let Some((comes, held)) = once {
            comes.send(()).unwrap();
            let _ = held.recv();
        }
    });
    let guard = on_each_line(move |line| {
        if line.contains("part=state writer before=starting after=running") {
            let hangs = Arc::clone(&hangs);
            store.put_in(At::TheReading, move || hangs());
        }
    });
    let mut start = pin!(building.try_start("second"));
    let is_released = async {
        let mut has_come = false;
        // A thread that hangs keeps Tokio's clock from going on by itself, and the ledger takes real time.
        for _ in 0..200 {
            thread::sleep(SECOND / 100);
            advance(SECOND / 20).await;
            has_come |= came.try_recv().is_ok();
            if has_come && building.slot(FAN).await.is_none() {
                return true;
            }
        }
        false
    };
    let is_released = select! {
        biased;
        started = &mut start => panic!("it did not wait for the state: {:?}", started.err()),
        is_released = is_released => is_released,
    };
    assert!(is_released, "{:?}", building.ledger());
    drop(lets_go);
    let node = start.await.unwrap();
    drop(guard);
    assert!(node.node.stop().await.is_in_order());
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
    let equipment = building.configuration().site().equipment();
    let nobody = alone(building.clock.clock());
    let look = look_for(&nobody, &store, &bound, equipment, this);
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
