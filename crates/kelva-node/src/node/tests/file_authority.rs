//! What the node file alone says of who may command what: the journal has each change of it before anything goes by it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use kelva_base::store::faults::At;
use kelva_base::store::{ChangeError, Store, StoreError};
use kelva_bench_device::Point as Simulated;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

use super::building::{Building, ON, fan, move_store, on_each_line, setpoint};
use super::counting::ask;
use super::failing::assert_the_next_start_goes_on;
use super::publishing::count;
use super::recording::runs_before;
use super::zone_data::LINE as LAST_LINE_BEFORE;
use crate::node::{NotJournaled, Part, StartFailed, StepEnd};

const KIND: &str = "node.file_authority.changed";

const CONFIRMED: &str =
    "confirmed = true\nconfirmed_by = \"Grace\"\nconfirmed_at = 2026-12-19T14:30:00Z";
const API: &str = "address = \"127.0.0.1:8080\"";

impl Building {
    /// Starts a node with this file and stops it. Gives the entries that the start has written.
    async fn run_with(&mut self, edits: &[(&str, &str)]) -> Vec<Json> {
        self.says(edits);
        let before = self.last_entry();
        let node = self.start("first").await;
        assert!(node.node.stop().await.is_in_order());
        self.entries_after(&before, KIND)
    }

    /// The entry of a start with the file of now, where `now` is what it says.
    fn entry(&self, now: &Json, before: Option<&Json>) -> Json {
        let node_file = self.configuration().file().to_string();
        json!({ "node_file": node_file, "now": now, "before": before, "previous_unreadable": false })
    }
}

/// The list as it is in the file, and with the fan alone.
fn lists() -> [String; 2] {
    let (fan, setpoint) = (fan(), setpoint());
    [
        format!("points = [\"{fan}\", \"{setpoint}\"]"),
        format!("points = [\"{fan}\"]"),
    ]
}

/// The digests themselves are pinned beside the code that makes them.
#[tokio::test(start_paused = true)]
async fn the_first_start_has_one_entry_with_nothing_before_and_the_next_with_the_same_file_none() {
    let mut building = Building::new().await;
    let entries = building.run_with(&[]).await;
    let [first] = &entries[..] else {
        panic!("{entries:?}");
    };
    assert_eq!(first["now"]["commands_per_minute"], 30);
    assert_eq!(*first, building.entry(&first["now"], None));
    let by = "SELECT concat_ws(' ', start, actor = subject, actor = (SELECT id FROM base_service WHERE code = 'node')) \
              FROM base_journal WHERE kind = 'node.file_authority.changed'";
    assert_eq!(ask(&building, by), ["1 1 1"]);
    // Whoever confirmed the level table is in the digest only.
    let named = "base_journal WHERE body LIKE '%Grace%'";
    assert_eq!(count(&building, named), "0");
    assert_eq!(building.run_with(&[]).await, [json!(null); 0]);
}

#[tokio::test(start_paused = true)]
async fn each_change_of_the_list_the_table_or_the_number_has_one_entry_with_both_sides() {
    let mut building = Building::new().await;
    let [both, only_fan] = lists();
    let first = building.run_with(&[(&both, &only_fan)]).await;
    let mut before = first[0]["now"].clone();
    let faster = format!("{API}\ncommands_per_minute = 31");
    let mut as_at_first = Vec::new();
    let starts: [(&[_], &[_]); 11] = [
        // A point is added.
        (&[], &["allow_list"]),
        (&[("demand = 10", "demand = 9")], &["level_table"]),
        (&[], &["level_table"]),
        (&[(CONFIRMED, "confirmed = false")], &["level_table"]),
        // It is confirmed again.
        (&[], &["level_table"]),
        (&[("Grace", "Ada")], &["level_table"]),
        (&[], &["level_table"]),
        (&[("14:30:00Z", "14:30:01Z")], &["level_table"]),
        (&[], &["level_table"]),
        (&[(API, &faster)], &["commands_per_minute"]),
        // A point is taken away, and the number is the default again.
        (
            &[(&both, &only_fan)],
            &["allow_list", "commands_per_minute"],
        ),
    ];
    for (edits, expected) in starts {
        let entries = building.run_with(edits).await;
        let [entry] = &entries[..] else {
            panic!("{edits:?}: {entries:?}");
        };
        let now = entry["now"].clone();
        assert_eq!(*entry, building.entry(&now, Some(&before)), "{edits:?}");
        let fields = now.as_object().unwrap();
        let changed = fields.iter().filter(|(it, now)| before[it] != **now);
        let changed: Vec<_> = changed.map(|(it, _)| it.as_str()).collect();
        assert_eq!(changed, expected, "{edits:?}");
        if edits.is_empty() {
            as_at_first.push(now.clone());
        }
        before = now;
    }
    assert!(as_at_first.iter().all(|it| *it == as_at_first[0]));
    assert_eq!(before, first[0]["now"]);
}

#[tokio::test(start_paused = true)]
async fn the_same_said_in_other_words_has_no_entry_and_a_changed_list_no_site_revision() {
    let mut building = Building::new().await;
    let [both, only_fan] = lists();
    let turned = format!(
        "# For the operators.\npoints = [\"{}\", \"{}\"]",
        setpoint(),
        fan()
    );
    let first = building.run_with(&[]).await;
    let written_out = "address = \"127.0.0.1:8081\"\ncommands_per_minute = 30";
    let in_other_words = [
        (&*both, &*turned),
        (API, written_out),
        ("14:30:00Z", "15:30:00+01:00"),
        ("port = 47808", "port = 47809"),
        ("Supply fan status", "Proof of the fan"),
    ];
    assert_eq!(building.run_with(&in_other_words).await, [json!(null); 0]);
    // It is the name of the point.
    assert_eq!(count(&building, "model_revision"), "2");
    let shorter = [
        (&*both, &*only_fan),
        ("Supply fan status", "Proof of the fan"),
    ];
    let entries = building.run_with(&shorter).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["before"], first[0]["now"]);
    assert_eq!(count(&building, "model_revision"), "2");
}

/// A start that gave up the search would journal the same list once more, or a change without what was in force before.
#[tokio::test(start_paused = true)]
async fn a_hundred_starts_and_a_thousand_entries_later_the_file_is_held_against_the_right_entry() {
    let mut building = Building::new().await;
    let [both, only_fan] = lists();
    let first = building.run_with(&[]).await;
    building.journals_a_hundred_starts_and_a_thousand_entries();
    assert_eq!(building.run_with(&[]).await, [json!(null); 0]);
    let entries = building.run_with(&[(&both, &only_fan)]).await;
    let expected = building.entry(&entries[0]["now"], Some(&first[0]["now"]));
    assert_eq!(entries, [expected]);
    // The newest one has a high number by now, and the one with a low number says something else.
    assert_eq!(
        building.run_with(&[(&both, &only_fan)]).await,
        [json!(null); 0]
    );
}

/// The newest entry is altered, or the disk has lost the page that it is on. Nobody knows what was in force then.
#[tokio::test(start_paused = true)]
async fn a_newest_entry_that_cannot_be_read_is_followed_by_one_new_entry_and_the_next_start_goes_by_it()
 {
    let [both, only_fan] = lists();
    for is_lost in [false, true] {
        let mut building = Building::new().await;
        let first = building.run_with(&[]).await;
        if is_lost {
            // So that the entry has its page with none that the next start needs.
            for _ in 0..4 {
                building.run_with(&[]).await;
            }
            building.lose_the_page_of(b"{\"node_file\":");
        } else {
            building.damage(
                "UPDATE base_journal SET body = replace(body, ':30', ':31') WHERE kind = 'node.file_authority.changed'",
            );
        }
        let now = &first[0]["now"];
        let mut anew = building.entry(now, None);
        anew["previous_unreadable"] = json!(true);
        assert_eq!(building.run_with(&[]).await, [anew], "{is_lost}");
        let entries = building.run_with(&[(&both, &only_fan)]).await;
        let expected = building.entry(&entries[0]["now"], Some(now));
        assert_eq!(entries, [expected], "{is_lost}");
    }
}

/// A node was killed before, and its value stays on the equipment for as long as no start gets through.
#[tokio::test(start_paused = true)]
async fn a_start_whose_entry_the_store_does_not_take_goes_by_nothing_and_the_next_one_writes_it() {
    let mut building = Building::new().await;
    let [both, only_fan] = lists();
    building.says(&[(&both, &only_fan)]);
    let node = building.start("first").await;
    let claim = node.turn_on_the_fan().await;
    node.crash().await;
    let (ledger, before) = (building.ledger(), building.last_entry());
    let sent = building.link.sent_by_node().len();

    building.says(&[]);
    // The step reads the newest entry first. From then on the store takes none of this kind.
    let (is_next, file) = (Arc::new(AtomicBool::new(false)), building.store());
    let store = Store::open(&file).unwrap();
    let reads = Arc::clone(&is_next);
    store.put_in(At::TheReading, move || {
        if reads.swap(false, Ordering::SeqCst) {
            let refuses = "CREATE TRIGGER refuses BEFORE INSERT ON base_journal \
                           WHEN NEW.kind = 'node.file_authority.changed' BEGIN SELECT RAISE(ABORT, 'no'); END";
            let store = rusqlite::Connection::open(&file).unwrap();
            store.execute_batch(refuses).unwrap();
        }
    });
    let is_up = Arc::new(AtomicBool::new(false));
    let has_one = Arc::clone(&is_up);
    let guard = on_each_line(move |line| {
        if line.contains(LAST_LINE_BEFORE) {
            is_next.store(true, Ordering::SeqCst);
        }
        has_one.fetch_or(line.contains("after=running"), Ordering::SeqCst);
    });
    for _ in 0..2 {
        let not_started = building.try_start("first").await.err().unwrap();
        let why = &not_started.why;
        let StartFailed::FileAuthority(NotJournaled::Change(ChangeError::NotStored(of))) = why
        else {
            panic!("{why:?}");
        };
        assert_eq!(*of, StoreError::OtherShape("base_journal").into());
        let says = "the start cannot record what the node file says of the allow list, the level table and the commands per \
                    minute: not stored: ";
        assert!(why.to_string().starts_with(says), "{why}");
        let steps = [Part::Journal, Part::Store].map(|part| (part, StepEnd::InOrder));
        assert_eq!(not_started.stopped.steps, steps);
        building.damage("DROP TRIGGER refuses");
    }
    drop((guard, store));
    assert!(!is_up.load(Ordering::SeqCst), "a part was up");
    assert_eq!(building.entries_after(&before, KIND), [json!(null); 0]);
    assert_eq!(building.link.sent_by_node().len(), sent);
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, Some(ON));
    assert_eq!(building.ledger(), ledger);

    assert_the_next_start_goes_on(&building, &claim).await;
    let entries = building.entries_after(&before, KIND);
    let first = &building.entries_after("0", KIND)[0]["now"];
    let expected = building.entry(&entries[0]["now"], Some(first));
    assert_eq!(entries, [expected]);
}

/// Nobody has seen the entry then, so the next start says of none that it cannot be read.
#[tokio::test(start_paused = true)]
async fn a_store_that_is_gone_refuses_the_start_and_is_no_damaged_entry() {
    let mut building = Building::new().await;
    let [both, only_fan] = lists();
    let first = building.run_with(&[(&both, &only_fan)]).await;
    building.says(&[]);
    let (store, away) = (building.store(), building.store().with_file_name("away"));
    let guard = on_each_line(move |line| {
        if line.contains(LAST_LINE_BEFORE) {
            move_store(&store, &away);
        }
    });
    let why = building.try_start("first").await.err().unwrap().why;
    drop(guard);
    let gone = matches!(
        why,
        StartFailed::FileAuthority(NotJournaled::Store(StoreError::Gone))
    );
    assert!(gone, "{why:?}");
    building.bring_store_back();
    let entries = building.run_with(&[]).await;
    let expected = building.entry(&entries[0]["now"], Some(&first[0]["now"]));
    assert_eq!(entries, [expected]);
}

/// It ends where a kill would leave the site revision without the entry.
#[tokio::test(start_paused = true)]
async fn a_start_that_ends_between_the_publication_and_the_entry_leaves_the_entry_to_the_next_one()
{
    let mut building = Building::new().await;
    let [both, only_fan] = lists();
    let first = building.run_with(&[]).await;
    let edits = [
        (&*both, &*only_fan),
        ("Supply fan status", "Proof of the fan"),
    ];
    building.says(&edits);
    let before = building.last_entry();
    let (ask, asked) = watch::channel(false);
    let stops = ask.clone();
    let guard = on_each_line(move |line| {
        if line.contains(LAST_LINE_BEFORE) {
            stops.send_replace(true);
        }
    });
    let start = building.start_with("first", building.connect(), ask, asked);
    let why = start.await.err().unwrap().why;
    drop(guard);
    assert!(matches!(why, StartFailed::Asked), "{why:?}");
    assert_eq!(building.entries_after(&before, KIND), [json!(null); 0]);
    assert_eq!(count(&building, "model_revision"), "2");

    let entries = building.run_with(&edits).await;
    let expected = building.entry(&entries[0]["now"], Some(&first[0]["now"]));
    assert_eq!(entries, [expected]);
    assert_eq!(count(&building, "model_revision"), "2");
    let run = runs_before(&building).pop().unwrap();
    assert_eq!(run["ended"], "stopped", "{run}");
    assert_eq!(building.run_with(&edits).await, [json!(null); 0]);
}
