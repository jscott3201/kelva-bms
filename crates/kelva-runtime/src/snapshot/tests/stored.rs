//! Snapshots in a node store, written as the state writer of a node writes them: by a service, in prepared changes.

use std::fs;
use std::os::unix::fs::FileExt;

use kelva_base::store::{Done, Prepared, SERVICE_LIMIT, ServiceWriter, Step, Store, StoreError};
use rusqlite::Connection;

use super::*;
use crate::frame::RunStart;
use crate::instance::Instance;
use crate::journal::SnapshotsRefused;
use crate::loader::OrderBook;
use crate::record::tests::Folder;
use crate::rule::RestartClass;
use crate::tests::made_up_rule::{another_revision, binding, with_a_basis};

const FILL: u8 = 0xAB;

fn writer(folder: &Folder) -> ServiceWriter {
    let store = Store::open(&folder.file()).unwrap();
    store
        .service_writer("state_writer", &[SHAPE], SERVICE_LIMIT)
        .unwrap()
}

/// Stores these in one change.
fn store(folder: &Folder, snapshots: impl IntoIterator<Item = Snapshot>) {
    let steps = { snapshots.into_iter() }.map(|it| Step::Run(it.into_statement()));
    let change = Prepared::of(None, steps.collect()).unwrap();
    assert_eq!(writer(folder).change(&change), Ok(Done::Stored(None)));
}

/// What the start after [`WRITTEN_BY`] finds of the instance on this equipment.
fn look(folder: &Folder, equipment: u16) -> Result<Checked, Refusal> {
    writer(folder).read(|moment| look_up(moment, &name(equipment), &next_start()))
}

/// A snapshot that takes so many bytes of a change. Its state is one byte again and again.
fn of_bytes(bytes: usize) -> Snapshot {
    let snapshot = snapshot(&NAME, &vec![FILL; bytes - snapshot(&NAME, b"").bytes()]);
    assert_eq!(snapshot.bytes(), bytes);
    snapshot
}

#[test]
fn a_stored_snapshot_comes_back_as_it_was_and_every_instance_has_its_own() {
    let folder = Folder::new();
    assert_eq!(look(&folder, 1).unwrap_err(), Refusal::NoSnapshot);
    // The bytes are no text, and none of them ends anything.
    let state: Vec<u8> = (0..=255).cycle().take(544_004).collect();
    let both = [snapshot(&NAME, &state), snapshot(&name(2), b"another")];
    store(&folder, both);

    let found = look(&folder, 1).unwrap();
    assert_eq!(
        (found.last_frame(), found.frame_number()),
        (&last_frame(), 12)
    );
    assert_eq!(found.engine_time(), Duration::from_secs(60));
    assert!(found.state == state);
    assert_eq!(look(&folder, 2).unwrap().state, b"another");
    assert_eq!(look(&folder, 3).unwrap_err(), Refusal::NoSnapshot);
}

/// Nothing but the row is there for the next start. The rule keeps its place among the seconds of a period, which is part of
/// its name.
#[test]
fn an_instance_goes_on_from_the_row_that_it_left_when_it_was_stopped() {
    const SECOND: Duration = Duration::from_secs(1);
    let (folder, table, book) = (Folder::new(), Table::new(), OrderBook::default());
    let losses = &table.losses;
    let runs = |instance: &mut Instance| {
        let wait = { instance.next_due() }.checked_duration_since(table.now().monotonic());
        table.clock.advance(wait.unwrap());
        table.take(5.0, None);
        instance.step(|| table.reads(), &table.latest).unwrap()
    };
    let mut before = Instance::start(table.bound(), equipment(1), table.now(), &book, losses);
    book.work_off();
    let [_, _, last] = [(); 3].map(|()| runs(&mut before));
    let left = before.capture(&start(WRITTEN_BY), || table.now());
    store(&folder, left);

    table.clock.advance(SECOND);
    let rule = table.bound();
    let found = writer(&folder).read(|moment| {
        Ok::<_, StoreError>(Found::look_for(moment, &rule, equipment(1), &next_start()))
    });
    let (found, now) = (found.unwrap(), table.reads());
    let mut after = Instance::start_from(rule, equipment(1), found, now, &book, losses);
    book.work_off();
    let first = runs(&mut after);
    assert_eq!(first.run.cause, RunStart::Restored);
    assert_eq!(first.due, last.due.saturating_add(SECOND * 5));
    assert_eq!(first.engine_time, last.engine_time + SECOND * 5);
    assert_eq!(first.run.offset, last.run.offset);
}

#[test]
fn a_snapshot_takes_the_place_of_the_one_before_and_each_value_is_in_the_column_of_its_name() {
    let folder = Folder::new();
    store(&folder, [1, 2].map(|it| snapshot(&name(it), b"first")));
    store(&folder, [snapshot(&NAME, b"second")]);
    assert_eq!(look(&folder, 1).unwrap().state, b"second");
    assert_eq!(look(&folder, 2).unwrap().state, b"first");
    let rows = "SELECT count(*) FROM runtime_snapshot WHERE start = 7 AND node_build = '0.1.0' \
                AND frame_number = 12 AND engine_time_ns = 60000000000 AND boot_ns = 61000000000 \
                AND at_utc_us = 1800000061000000 AND clock_trusted = 1 AND boot = 'boot-1' \
                AND silence_left_ns = 9000000000";
    let connection = Connection::open(folder.file()).unwrap();
    assert_eq!(connection.query_row(rows, [], |row| row.get(0)), Ok(2));
}

/// The row is found by the rule and the equipment. So one of another program is there, and is refused for what it is.
#[test]
fn a_row_of_the_same_rule_and_equipment_with_another_program_is_found_and_refused() {
    let folder = Folder::new();
    let other = another_revision().bind([binding()], &Table::new().latest);
    let other = InstanceName::of(&with_a_basis(other.unwrap()), equipment(1));
    store(&folder, [snapshot(&other, b"a state")]);
    assert_eq!(look(&folder, 1).unwrap_err(), Refusal::OtherInstance);
}

/// Puts a row into the table that no change of a service can have written.
fn insert_by_hand(folder: &Folder, snapshot: Snapshot) {
    drop(writer(folder));
    let mut connection = Connection::open(folder.file()).unwrap();
    let change = connection.transaction().unwrap();
    let sealed = SNAPSHOTS.sealed(snapshot.0);
    SNAPSHOTS.insert(&change, sealed).unwrap();
    change.commit().unwrap();
}

/// Breaks the list of the pages that a value of nothing but `fill` goes on in, so that nobody can read all of it.
fn break_the_pages_of(folder: &Folder, fill: u8) {
    folder.by_hand("PRAGMA wal_checkpoint(TRUNCATE)");
    let size = Connection::open(folder.file()).unwrap();
    let size = size.query_row("PRAGMA page_size", [], |row| row.get::<_, u16>(0));
    let size = usize::from(size.unwrap());
    let file = fs::File::options().write(true).open(folder.file()).unwrap();
    let pages = fs::read(folder.file()).unwrap();
    let mut broken = 0;
    for (number, page) in pages.chunks(size).enumerate() {
        // Such a page begins with the number of the next one.
        if page[4..].iter().all(|byte| *byte == fill) {
            file.write_all_at(&[0xFF; 4], (number * size) as u64)
                .unwrap();
            broken += 1;
        }
    }
    assert!(broken > 1000, "{broken}");
}

/// The longest one that can be stored is read whole. One byte more is refused by its length alone: nobody could read it,
/// and nobody tries.
#[test]
fn a_row_that_no_change_can_hold_is_refused_before_it_is_read() {
    let longest = of_bytes(MOST_BYTES);
    let folder = Folder::new();
    store(&folder, [longest.clone()]);
    let found = Sql::Blob(look(&folder, 1).unwrap().state);
    assert!(found == longest.0[STATE]);
    break_the_pages_of(&folder, FILL);
    let refusal = look(&folder, 1).unwrap_err();
    assert!(matches!(refusal, Refusal::Unreadable(_)), "{refusal:?}");

    let too_long = of_bytes(MOST_BYTES + 1);
    let step = Step::Run(too_long.clone().into_statement());
    let refused = Prepared::of(None, vec![step]).unwrap_err();
    assert_eq!(refused, StoreError::TooMuch);
    let folder = Folder::new();
    insert_by_hand(&folder, too_long);
    let refusal = Refusal::TooLong(MOST_BYTES + 1);
    assert_eq!(look(&folder, 1).unwrap_err(), refusal);
    break_the_pages_of(&folder, FILL);
    assert_eq!(look(&folder, 1).unwrap_err(), refusal);
}

/// Somebody has altered the row, and no rule of the table stops them.
#[test]
fn whatever_is_altered_in_a_stored_row_is_refused_with_a_code() {
    let other = equipment(2);
    for (set, code) in [
        ("rule = 'MADE-UP-2'", "no_snapshot"),
        (&*format!("equipment = '{other}'"), "no_snapshot"),
        ("program_key = zeroblob(32)", "damaged"),
        ("bound = zeroblob(31)", "damaged"),
        ("start = start - 1", "damaged"),
        ("engine_version = '0.12.0'", "damaged"),
        ("engine_version = CAST(x'ff' AS TEXT)", "damaged"),
        ("node_build = ''", "damaged"),
        ("frame_number = -1", "damaged"),
        ("engine_time_ns = engine_time_ns + 1", "damaged"),
        ("boot = 'boot-2'", "damaged"),
        ("boot_ns = 0", "damaged"),
        ("at_utc_us = at_utc_us + 1", "damaged"),
        ("clock_trusted = 2", "damaged"),
        ("silence_left_ns = silence_left_ns + 1", "damaged"),
        ("silence_left_ns = NULL", "damaged"),
        ("state = x''", "damaged"),
        ("state = zeroblob(5000000)", "damaged"),
        ("digest = zeroblob(32)", "damaged"),
        ("digest = x''", "damaged"),
    ] {
        let folder = Folder::new();
        store(&folder, [snapshot(&NAME, b"a state")]);
        folder.by_hand(&format!("UPDATE runtime_snapshot SET {set}"));
        assert_eq!(look(&folder, 1).unwrap_err().code(), code, "{set}");
    }
}

/// The table does not let that happen, so somebody has taken its rule away for as long as it took.
#[test]
fn a_column_without_a_value_is_refused_with_a_code() {
    let rule = |sql: &str| {
        let set = format!("UPDATE sqlite_schema SET sql = '{sql}' WHERE name = 'runtime_snapshot'");
        format!("PRAGMA writable_schema = ON; {set}")
    };
    for column in SNAPSHOTS.columns {
        let folder = Folder::new();
        store(&folder, [snapshot(&NAME, b"a state")]);
        // Each needs a connection that has read the text of the one before.
        folder.by_hand(&rule(&SHAPE.table.replace(" NOT NULL", "")));
        folder.by_hand(&format!("UPDATE runtime_snapshot SET {column} = NULL"));
        folder.by_hand(&rule(SHAPE.table));
        let code = match *column {
            "rule" | "equipment" => "no_snapshot",
            _ => "damaged",
        };
        assert_eq!(look(&folder, 1).unwrap_err().code(), code, "{column}");
    }
}

#[test]
fn a_table_that_nobody_can_read_is_an_unreadable_snapshot_and_no_panic() {
    for part in [SHAPE.name, SHAPE.indexes[0].0] {
        let folder = Folder::new();
        store(&folder, [snapshot(&NAME, b"a state")]);
        folder.damages(part);
        let refusal = look(&folder, 1).unwrap_err();
        assert!(matches!(refusal, Refusal::Unreadable(_)), "{refusal:?}");
    }
}

/// Puts one into the store that this start wrote with this version of the engine.
fn insert_of(folder: &Folder, equipment: u16, start: u64, version: &str) {
    let Snapshot(mut values) = written_by(start, &name(equipment), b"a state");
    values[ENGINE_VERSION] = version.to_owned().into();
    insert_by_hand(folder, Snapshot(values));
}

fn refused(folder: &Folder, this: u64) -> Result<Option<SnapshotsRefused>, StoreError> {
    writer(folder).read(|moment| refused_by_version(moment, &start(this)))
}

#[test]
fn a_start_counts_the_snapshots_of_the_last_stop_that_another_version_wrote_and_no_others() {
    let folder = Folder::new();
    assert_eq!(refused(&folder, WRITTEN_BY + 1), Ok(None));
    store(&folder, [1, 2].map(|it| snapshot(&name(it), b"a state")));
    insert_of(&folder, 3, WRITTEN_BY - 1, "0.12.0");
    assert_eq!(refused(&folder, WRITTEN_BY + 1), Ok(None));

    for equipment in 4..7 {
        insert_of(&folder, equipment, WRITTEN_BY, "0.12.0");
    }
    // One that is damaged is refused for that, and no text that is no version gets into the journal.
    insert_of(&folder, 7, WRITTEN_BY, "0.12.0");
    let damaged = format!("WHERE equipment = '{}'", equipment(7));
    folder.by_hand(&format!(
        "UPDATE runtime_snapshot SET boot_ns = 0 {damaged}"
    ));
    insert_of(&folder, 8, WRITTEN_BY, "\"\n0.12.0");
    let of_the_last_stop = SnapshotsRefused {
        engine_version: "0.12.0".to_owned(),
        snapshots: 3,
    };
    let found = refused(&folder, WRITTEN_BY + 1);
    assert_eq!(found, Ok(Some(of_the_last_stop.clone())));
    // The start before had some too, and this one is not that start's.
    let one = SnapshotsRefused {
        snapshots: 1,
        ..of_the_last_stop
    };
    assert_eq!(refused(&folder, WRITTEN_BY), Ok(Some(one)));
    for other in [0, 1, WRITTEN_BY + 2, u64::MAX] {
        assert_eq!(refused(&folder, other), Ok(None), "{other}");
    }

    folder.damages(SHAPE.name);
    assert!(refused(&folder, WRITTEN_BY + 1).is_err());
}

/// To compare it with the version of this node would read all of it, however long it is.
#[test]
fn a_text_that_is_too_long_for_a_version_is_not_even_read_and_the_longest_version_is_counted() {
    let folder = Folder::new();
    insert_of(&folder, 1, WRITTEN_BY, &"9".repeat(MOST_BYTES));
    break_the_pages_of(&folder, b'9');
    let read = "SELECT max(engine_version) FROM runtime_snapshot";
    let hand = Connection::open(folder.file()).unwrap();
    assert!(
        hand.query_row(read, [], |row| row.get::<_, String>(0))
            .is_err()
    );
    assert_eq!(refused(&folder, WRITTEN_BY + 1), Ok(None));

    let folder = Folder::new();
    insert_of(&folder, 1, WRITTEN_BY, &"9".repeat(65));
    assert_eq!(refused(&folder, WRITTEN_BY + 1), Ok(None));
    insert_of(&folder, 2, WRITTEN_BY, &"9".repeat(64));
    let counted = refused(&folder, WRITTEN_BY + 1).unwrap().unwrap();
    assert_eq!(counted.snapshots, 1);
}

/// It is not worth a look into the store: there is no table here, and that would be told.
#[test]
fn a_start_looks_for_the_snapshot_of_a_rule_only_when_its_class_can_go_on_from_one() {
    let found = |folder: &Folder, class| {
        let mut rule = Table::new().bound();
        rule.restart_class = class;
        let mut connection = Connection::open(folder.file()).unwrap();
        let moment = connection.transaction().unwrap();
        Found::look_for(&moment, &rule, equipment(1), &next_start())
    };
    let folder = Folder::new();
    for class in [RestartClass::Counter, RestartClass::Daily] {
        let nothing = found(&folder, class).snapshot;
        assert_eq!(nothing.unwrap_err(), Refusal::NoSnapshot, "{class:?}");
    }
    let unreadable = found(&folder, RestartClass::DelayAndWindow).snapshot;
    assert!(matches!(unreadable, Err(Refusal::Unreadable(_))));

    let folder = Folder::new();
    store(&folder, [snapshot(&NAME, b"a state")]);
    let there = found(&folder, RestartClass::DelayAndWindow);
    assert_eq!(there.snapshot.unwrap().state, b"a state");
    assert_eq!(there.boot, next_start().boot);
    let nothing = found(&folder, RestartClass::Counter).snapshot;
    assert_eq!(nothing.unwrap_err(), Refusal::NoSnapshot);

    // Nobody could look at all, such as when the store stays busy.
    let found = Found::unreadable(StoreError::Busy, &next_start());
    assert_eq!(found.snapshot.unwrap_err().code(), "damaged");
    assert_eq!(found.boot, next_start().boot);
}
