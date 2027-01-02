//! The number of a start: who has it, and that a node without one of its own does not run.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::time::Duration;

use kelva_base::id::ServiceId;
use kelva_base::journal::{NodeService, NotAppended};
use kelva_base::store::start::NotRaised;
use kelva_base::store::{ChangeError, StoreError};
use tokio::time::sleep;

use super::building::{Building, Folder, Running, SECOND, fan, tables};
use crate::node::start::TABLES;
use crate::node::{NotCounted, Part, StartFailed, StepEnd};

/// The answers to a question to the store, each as a text.
pub fn ask(building: &Building, question: &str) -> Vec<String> {
    let store = rusqlite::Connection::open(building.store()).unwrap();
    let mut question = store.prepare(question).unwrap();
    let answers = question.query_map([], |row| row.get(0)).unwrap();
    answers.map(Result::unwrap).collect()
}

/// The last entry of the journal, whichever that is.
const IS_LAST: &str = "sequence = (SELECT max(sequence) FROM base_journal)";

/// The numbers of the starts that the store has counted.
fn counted(building: &Building) -> Vec<String> {
    ask(
        building,
        "SELECT CAST(start AS TEXT) FROM base_start ORDER BY start",
    )
}

/// The start that a sample of this node has in the API.
async fn start_of_a_sample(node: &Running) -> u64 {
    let (status, point) = node.api.get(&format!("/api/v0/points/{}", fan())).await;
    assert_eq!(status, 200, "{point}");
    point["last_sample"]["start"].as_u64().unwrap()
}

/// Every file beside the store and the store itself, with what is in it.
pub fn files(building: &Building) -> BTreeMap<String, Vec<u8>> {
    let folder = fs::read_dir(building.store().parent().unwrap()).unwrap();
    let files = folder.map(|file| {
        let file = file.unwrap();
        let name = file.file_name().into_string().unwrap();
        (name, fs::read(file.path()).unwrap())
    });
    files.collect()
}

/// Each file that is not as it was, with its size before and after.
fn changed(before: &BTreeMap<String, Vec<u8>>, after: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let size = |file: Option<&Vec<u8>>| {
        file.map_or_else(|| "missing".to_owned(), |it| format!("{} bytes", it.len()))
    };
    let names: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    let files = names
        .into_iter()
        .map(|name| (name, before.get(name), after.get(name)));
    let changed = files.filter(|(_, before, after)| before != after);
    let told = changed.map(|(name, before, after)| {
        format!("{name}: {} before, {} after", size(before), size(after))
    });
    told.collect()
}

#[test]
fn a_file_that_changed_is_named_with_its_size_before_and_after_also_when_that_is_the_same() {
    let files = |files: &[(&str, &str)]| {
        let files = files.iter();
        files
            .map(|(name, bytes)| ((*name).to_owned(), bytes.as_bytes().to_vec()))
            .collect()
    };
    let before = files(&[
        ("gone", "1"),
        ("node.db", "one"),
        ("node.db-wal", "12"),
        ("same", ""),
    ]);
    let after = files(&[
        ("new", ""),
        ("node.db", "two"),
        ("node.db-wal", "123"),
        ("same", ""),
    ]);
    assert_eq!(changed(&before, &before), Vec::<String>::new());
    let expected = [
        "gone: 1 bytes before, missing after",
        "new: missing before, 0 bytes after",
        "node.db: 3 bytes before, 3 bytes after",
        "node.db-wal: 2 bytes before, 3 bytes after",
    ];
    assert_eq!(changed(&before, &after), expected);
}

/// A building whose node ran and was stopped, after somebody did this to its store.
pub async fn after(does: &str) -> Building {
    let (building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    let store = rusqlite::Connection::open(building.store()).unwrap();
    store.execute_batch(does).unwrap();
    building
}

/// A node that does not get past its store: it says why, sends nothing and leaves the files as they were.
pub async fn refused(building: &Building) -> StartFailed {
    let before = files(building);
    let sent = building.link.sent_by_node().len();
    let not_started = building.try_start("first").await.err().unwrap();
    sleep(60 * SECOND).await;
    assert_eq!(building.link.sent_by_node().len(), sent);
    let steps = &not_started.stopped.steps;
    assert_eq!(*steps, [(Part::Store, StepEnd::InOrder)]);
    let changed = changed(&before, &files(building));
    assert!(changed.is_empty(), "the files changed: {changed:#?}");
    not_started.why
}

/// All of it is in one run of the boot clock, and the wall clock is a year behind at each start.
#[tokio::test(start_paused = true)]
async fn the_samples_of_a_later_start_have_a_higher_number_also_when_the_clock_was_set_back() {
    let building = Building::new().await;
    for expected in 1..=3 {
        let node = building.start("first").await;
        assert_eq!(start_of_a_sample(&node).await, expected);
        node.turn_on_the_fan().await;
        assert!(node.node.stop().await.is_in_order());
        let now = building.clock.clock().now().civil();
        let year = Duration::from_secs(365 * 24 * 60 * 60);
        building.clock.set_civil(now - year);
    }
    assert_eq!(counted(&building), ["1", "2", "3"]);
    // The boot id tells runs of the boot clock apart, and there was one.
    let boots = "SELECT made_in_boot FROM points_claim";
    assert_eq!(ask(&building, boots), ["first"; 3]);
}

/// What makes the site revisions of a store those that v0.2 has written. Each was one row and a document for each section.
const WITH_WHOLE_SECTIONS: &str = "\
DROP TABLE model_revision_part; DROP TABLE model_section_part; DROP TABLE model_revision;
CREATE TABLE model_section_document (
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    document TEXT NOT NULL
) STRICT;
CREATE UNIQUE INDEX model_section_document_by_digest ON model_section_document (digest);
CREATE TABLE model_revision (
    number INTEGER PRIMARY KEY AUTOINCREMENT CHECK (number > 0),
    published_utc_us INTEGER NOT NULL,
    publisher TEXT NOT NULL,
    summary TEXT NOT NULL,
    node_version TEXT NOT NULL,
    pins TEXT NOT NULL,
    sections TEXT NOT NULL,
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    record_digest BLOB NOT NULL CHECK (length(record_digest) = 32)
) STRICT;
INSERT INTO model_section_document VALUES (zeroblob(32), '{}');
INSERT INTO model_revision VALUES (1, 0, 'A', 'B', '0.2.0', '{}', '{}', zeroblob(32), zeroblob(32))";

/// What makes the inputs of a store those that v0.2 has written: each with one unit, and with the rows that it has.
const WITH_ONE_UNIT: &str = "\
ALTER TABLE runtime_binding_input RENAME TO with_two_units;
CREATE TABLE runtime_binding_input (
    binding TEXT NOT NULL REFERENCES runtime_binding (id),
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    input TEXT NOT NULL,
    point TEXT NOT NULL,
    unit TEXT,
    scale TEXT CHECK (scale IN ('absolute', 'difference')),
    max_age_ns INTEGER CHECK (max_age_ns > 0),
    range_low REAL,
    range_high REAL,
    device_fault TEXT NOT NULL CHECK (device_fault IN ('hold', 'pass')),
    fault_reason TEXT CHECK (trim(fault_reason) <> ''),
    fault_approved_by TEXT,
    fault_approved_by_name TEXT,
    fault_approved_by_file BLOB CHECK (length(fault_approved_by_file) = 32),
    out_of_service TEXT NOT NULL CHECK (out_of_service IN ('hold', 'pass')),
    chosen_by TEXT,
    chosen_by_name TEXT,
    chosen_by_file BLOB CHECK (length(chosen_by_file) = 32),
    PRIMARY KEY (binding, ordinal),
    CHECK ((unit IS NULL) = (scale IS NULL)),
    CHECK ((range_low IS NULL) = (range_high IS NULL)),
    CHECK ((device_fault = 'pass') = (fault_reason IS NOT NULL)),
    CHECK ((device_fault = 'pass') = (fault_approved_by IS NOT NULL) + (fault_approved_by_file IS NOT NULL)),
    CHECK ((fault_approved_by IS NULL) = (fault_approved_by_name IS NULL)),
    CHECK ((chosen_by IS NULL) <> (chosen_by_file IS NULL)),
    CHECK ((chosen_by IS NULL) = (chosen_by_name IS NULL))
) STRICT, WITHOUT ROWID;
INSERT INTO runtime_binding_input SELECT binding, ordinal, input, point, unit, scale, max_age_ns, range_low, range_high,
    device_fault, fault_reason, fault_approved_by, fault_approved_by_name, fault_approved_by_file, out_of_service,
    chosen_by, chosen_by_name, chosen_by_file FROM with_two_units;
DROP TABLE with_two_units";

/// Also when the table belongs to a part that would start much later. Nothing is written then, so the start is not
/// counted either.
#[tokio::test(start_paused = true)]
async fn a_table_of_another_shape_is_refused_by_its_name_before_anything_is_written() {
    let altered = [
        "base_start",
        "faults_newest_event",
        "points_claim",
        "base_journal",
        "model_section_part",
        "model_revision_part",
        "model_revision",
        "model_draft",
        "model_draft_change",
        "runtime_program",
        "runtime_program_revision",
        "runtime_program_engine",
        "runtime_program_file",
        "runtime_binding",
        "runtime_binding_input",
        "runtime_snapshot",
    ];
    let altered = altered.map(|table| {
        let does = format!("ALTER TABLE {table} ADD COLUMN note TEXT");
        (table, does)
    });
    // That of an earlier build, with the events that it has stored. It misses a table that this build has, and does not get it.
    let does =
        "CREATE TABLE faults_event (sequence INTEGER PRIMARY KEY); DROP TABLE faults_newest_event";
    let of_before = ("faults_event", does.to_owned());
    let with_whole_sections = ("model_revision", WITH_WHOLE_SECTIONS.to_owned());
    let with_one_unit = ("runtime_binding_input", WITH_ONE_UNIT.to_owned());
    let of_before = [of_before, with_whole_sections, with_one_unit];
    for (table, does) in altered.into_iter().chain(of_before) {
        let building = after(&does).await;
        let before = tables(&building.store());
        let why = refused(&building).await;
        assert_eq!(tables(&building.store()), before, "{table}");
        let is_named =
            matches!(why, StartFailed::Store(StoreError::OtherShape(name)) if name == table);
        assert!(is_named, "{table}: {why:?}");
        let words = why.to_string();
        assert!(words.contains(&format!("the table {table} ")), "{words}");
        assert_eq!(counted(&building), ["1"], "{table}");
    }
}

/// A crate with a new table that is missing in the list would have its table compared only when it opens it, after
/// the start is counted.
#[tokio::test(start_paused = true)]
async fn every_table_of_a_running_node_is_one_that_its_start_compares() {
    let (building, node) = Building::with_node().await;
    let mut compared = TABLES.map(|shape| shape.name);
    compared.sort_unstable();
    assert_eq!(tables(&building.store()), compared);
    assert!(node.node.stop().await.is_in_order());
}

#[tokio::test(start_paused = true)]
async fn a_node_that_gets_no_number_does_not_run() {
    let highest = format!("UPDATE base_start SET start = {}", i64::MAX);
    let building = after(&highest).await;
    for _ in 0..2 {
        let why = refused(&building).await;
        let no_number = ChangeError::NotStored(NotCounted::Number(NotRaised::NoNumberLeft));
        assert!(
            matches!(&why, StartFailed::NotCounted(it) if *it == no_number),
            "{why:?}"
        );
        let words = why.to_string();
        assert!(words.contains("this start cannot be counted"), "{words}");
    }

    let building = after("UPDATE sqlite_sequence SET seq = 'many' WHERE name = 'base_start'").await;
    let why = refused(&building).await;
    let StartFailed::NotCounted(ChangeError::NotStored(NotCounted::Number(NotRaised::Store(_)))) =
        why
    else {
        panic!("{why:?}");
    };
}

/// The number would be there, and the journal cannot take the entry of the start. So neither is stored.
#[tokio::test(start_paused = true)]
async fn a_node_whose_start_gets_no_entry_does_not_run_and_is_not_counted() {
    let highest = format!("sequence = {}", i64::MAX);
    let damaged = "hash = x'00'".to_owned();
    for (does, expected) in [
        (highest, NotAppended::NoNumberLeft),
        (damaged, NotAppended::LastIsDamaged),
    ] {
        let does = format!(
            "PRAGMA ignore_check_constraints = ON; UPDATE base_journal SET {does} WHERE {IS_LAST}"
        );
        let building = after(&does).await;
        let why = refused(&building).await;
        let words = why.to_string();
        let StartFailed::NotCounted(ChangeError::NotStored(NotCounted::Entry(why))) = why else {
            panic!("{why:?}");
        };
        assert_eq!(why, expected);
        assert!(
            words.contains("the last entry of the node journal"),
            "{words}"
        );
        assert_eq!(counted(&building), ["1"]);
    }
}

/// An entry in it would be under an id that no reader takes. The message says in which table to look.
#[tokio::test(start_paused = true)]
async fn a_node_whose_journal_has_garbage_for_its_id_does_not_run_and_is_not_counted() {
    let building = after("UPDATE base_journal_identity SET id = 'jn_garbage'").await;
    let why = refused(&building).await;
    assert!(matches!(why, StartFailed::NotCounted(_)), "{why:?}");
    let words = why.to_string();
    let names = "the table base_journal_identity has no id of a journal";
    assert!(words.contains(names), "{words}");
    assert_eq!(counted(&building), ["1"]);
}

/// The power can go after any part of the log is on the disk. The next start takes what is stored in it.
#[tokio::test(start_paused = true)]
async fn a_start_leaves_no_entry_in_a_journal_without_an_id_wherever_it_is_cut_off() {
    // A frame of the log is a page and what the log says of it, and the log has a head of its own.
    const FRAME: usize = 24 + 4096;
    const HEAD: usize = 32;
    let from_before = after("DELETE FROM base_journal_identity").await;
    for (building, start) in [(Building::new().await, 1), (from_before, 2)] {
        let node = building.start("first").await;
        let [store, log] = ["node.db", "node.db-wal"].map(|name| files(&building)[name].clone());
        assert!(node.node.stop().await.is_in_order());
        let frames = (log.len() - HEAD) / FRAME;
        let left = |frames: usize| {
            let cut_off = Folder::new();
            let path = cut_off.store();
            fs::write(&path, &store).unwrap();
            let log = &log[..HEAD + frames * FRAME];
            fs::write(path.with_file_name("node.db-wal"), log).unwrap();
            let is_there = tables(&path);
            let store = rusqlite::Connection::open(&path).unwrap();
            let count = |table: &str, which: &str| -> i64 {
                if !is_there.iter().any(|it| it == table) {
                    return 0;
                }
                let question = format!("SELECT count(*) FROM {table} WHERE {which}");
                store.query_row(&question, [], |row| row.get(0)).unwrap()
            };
            (
                count("base_journal", &format!("start = {start}")),
                count("base_journal_identity", "true"),
            )
        };
        let left: Vec<_> = (0..=frames).map(left).collect();
        assert_eq!(left.first(), Some(&(0, 0)));
        // However many entries a start stores.
        assert!(matches!(left.last(), Some((1.., 1))), "{left:?}");
        assert!(!left.iter().any(|it| matches!(it, (1.., 0))), "{left:?}");
    }
}

/// Also one that writes nothing yet.
#[tokio::test(start_paused = true)]
async fn each_service_has_an_id_from_the_first_start_on_which_a_copy_of_the_store_has_too() {
    let ids = |building: &Building| {
        let rows = ask(building, "SELECT code || ' ' || id FROM base_service");
        let rows = rows.iter().map(|row| row.split_once(' ').unwrap());
        let ids = rows.map(|(code, id)| (code.to_owned(), id.parse::<ServiceId>().unwrap()));
        ids.collect::<BTreeMap<_, _>>()
    };
    let (building, node) = Building::with_node().await;
    let first = ids(&building);
    let codes = BTreeSet::from(NodeService::ALL.map(NodeService::code));
    assert!(first.keys().eq(codes.iter()), "{first:?}");
    // It has the code of the part that it is.
    assert!(first.contains_key(Part::Recorder.code()), "{first:?}");
    assert!(node.node.stop().await.is_in_order());
    let copy = Building::new().await;
    let store = rusqlite::Connection::open(building.store()).unwrap();
    let to = copy.store();
    store.execute("VACUUM INTO ?", [to.to_str()]).unwrap();
    drop(store);
    for building in [building, copy] {
        let node = building.start("second").await;
        assert!(node.node.stop().await.is_in_order());
        assert_eq!(ids(&building), first);
    }
}

/// The node before had one service less.
#[tokio::test(start_paused = true)]
async fn a_service_that_an_earlier_build_did_not_know_gets_its_id_at_the_next_start_and_the_others_keep_theirs()
 {
    let rows = "SELECT code || ' ' || id FROM base_service ORDER BY code";
    let building = after("DELETE FROM base_service WHERE code = 'node_file'").await;
    let before = ask(&building, rows);
    assert_eq!(before.len(), 3, "{before:?}");
    let mut found = Vec::new();
    for _ in 0..2 {
        let node = building.start("second").await;
        assert!(node.node.stop().await.is_in_order());
        let now = ask(&building, rows);
        assert_eq!(now[..3], before);
        assert!(now[3].starts_with("node_file sv_"), "{now:?}");
        found.push(now);
    }
    // The start after it gives none a second time.
    assert_eq!(found[0], found[1]);
}

#[tokio::test(start_paused = true)]
async fn an_id_of_a_service_that_is_none_refuses_the_start_whichever_service_has_it() {
    for service in NodeService::ALL {
        let code = service.code();
        let building = after(&format!(
            "UPDATE base_service SET id = '{}' WHERE code = '{code}'",
            fan()
        ))
        .await;
        let why = refused(&building).await;
        assert!(matches!(why, StartFailed::NotCounted(_)), "{why:?}");
        assert!(why.to_string().contains("node service"), "{code}: {why}");
    }
}

/// The id that is made for a start that is not stored is nobody's. The next start makes another one, and every start
/// after it has that one. The id of the journal is not left behind either.
#[tokio::test(start_paused = true)]
async fn the_node_writes_by_the_id_that_the_store_has_for_it_also_after_a_start_that_was_not_stored()
 {
    let highest = i64::MAX;
    let building = after(&format!(
        "DELETE FROM base_service; DELETE FROM base_journal_identity; \
         UPDATE base_journal SET sequence = {highest} WHERE {IS_LAST}"
    ))
    .await;
    let why = refused(&building).await;
    assert!(matches!(why, StartFailed::NotCounted(_)), "{why:?}");
    let in_the_store = "SELECT id FROM base_service";
    assert_eq!(ask(&building, in_the_store), [""; 0]);
    let of_the_journal = "SELECT id FROM base_journal_identity";
    assert_eq!(ask(&building, of_the_journal), [""; 0]);

    let store = rusqlite::Connection::open(building.store()).unwrap();
    let back = "UPDATE base_journal SET sequence = (SELECT count(*) FROM base_journal)";
    store
        .execute_batch(&format!("{back} WHERE {IS_LAST}"))
        .unwrap();
    drop(store);
    for _ in 0..2 {
        let node = building.start("first").await;
        assert!(node.node.stop().await.is_in_order());
    }
    let by = ask(
        &building,
        "SELECT concat_ws(' ', actor, subject) FROM base_journal \
         WHERE start > 1 AND kind GLOB 'node.*'",
    );
    let of_the_node = format!("{in_the_store} WHERE code = 'node'");
    let [id] = &*ask(&building, &of_the_node) else {
        panic!("not one id");
    };
    assert_eq!(by, vec![format!("{id} {id}"); 4]);
}

/// Every store of the version before has no table of the generations at its first start with this one.
#[tokio::test(start_paused = true)]
async fn a_store_gets_the_table_that_it_misses_unless_another_one_is_not_of_this_node() {
    let none = "DROP TABLE base_writer";
    let building = after(&format!(
        "{none}; ALTER TABLE points_claim ADD COLUMN note TEXT"
    ))
    .await;
    let why = refused(&building).await;
    let other = StoreError::OtherShape("points_claim");
    assert!(
        matches!(&why, StartFailed::Store(it) if *it == other),
        "{why:?}"
    );

    let building = after(none).await;
    let node = building.start("first").await;
    let generation = "SELECT concat_ws(' ', part, generation) FROM base_writer ORDER BY part";
    let expected = ["event_recorder 1", "state_writer 1"];
    assert_eq!(ask(&building, generation), expected);
    assert!(node.node.stop().await.is_in_order());
}
