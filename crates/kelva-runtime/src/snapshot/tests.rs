//! That a snapshot comes back as it was, for the next start and the same instance only, and what is refused.

mod names;
mod stored;

use std::sync::LazyLock;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::digest::Digest;
use kelva_base::id::EquipmentId;
use kelva_base::store::StoreError;
use proptest::prelude::*;

use super::*;
use crate::binding::BoundRule;
use crate::row::blob;
use crate::tests::made_up_rule::Table;

/// The start that captures.
const WRITTEN_BY: u64 = 7;

/// Some of the columns, by their place among the values of a row.
const START: usize = 4;
const ENGINE_VERSION: usize = 5;
const SILENCE_LEFT: usize = 13;
const STATE: usize = 14;

/// The instance that most of the snapshots here are of.
static NAME: LazyLock<InstanceName> = LazyLock::new(|| name(1));

pub(crate) fn start(number: u64) -> ThisStart {
    ThisStart {
        number,
        boot: BootId::new("boot-1").unwrap(),
        build: "0.1.0".to_owned(),
    }
}

/// The one that a snapshot of [`WRITTEN_BY`] is for.
fn next_start() -> ThisStart {
    start(WRITTEN_BY + 1)
}

pub(crate) fn equipment(number: u16) -> EquipmentId {
    EquipmentId::mint(UNIX_EPOCH + Duration::from_millis(number.into()), [1; 10]).unwrap()
}

/// The made-up rule on this equipment.
pub(crate) fn name(equipment_number: u16) -> InstanceName {
    static BOUND: LazyLock<BoundRule> = LazyLock::new(|| Table::new().bound());
    InstanceName::of(&BOUND, equipment(equipment_number))
}

fn last_frame() -> LastFrame {
    static LAST: LazyLock<LastFrame> = LazyLock::new(|| {
        let table = Table::new();
        table.clock.advance(Duration::from_secs(61));
        LastFrame {
            mark: Mark::of(&start(WRITTEN_BY).boot, table.reads()),
            silence_left: Some(Duration::from_secs(9)),
        }
    });
    LAST.clone()
}

/// A snapshot with this for the engine's bytes, after the frame 12 of a rule that runs each 5 s.
fn snapshot(name: &InstanceName, state: &[u8]) -> Snapshot {
    written_by(WRITTEN_BY, name, state)
}

/// The same from the start with this number.
pub(crate) fn written_by(number: u64, name: &InstanceName, state: &[u8]) -> Snapshot {
    let frame = (12, Duration::from_secs(60));
    Snapshot::of(name, &start(number), frame, &last_frame(), state.to_vec())
}

/// Its row, with the right digest behind it, after `alters` did something to the values.
fn row(alters: impl FnOnce(&mut [Sql; VALUES])) -> Vec<Sql> {
    let Snapshot(mut values) = snapshot(&NAME, b"a state");
    alters(&mut values);
    SNAPSHOTS.sealed(values).collect()
}

fn judge(row: Vec<Sql>) -> Result<Checked, Refusal> {
    check::judge(row, &NAME, &next_start())
}

#[test]
fn a_snapshot_is_good_for_the_start_right_after_the_one_that_wrote_it_and_for_no_other() {
    let judge = |this| check::judge(row(|_| {}), &NAME, &start(this)).map(|_| ());
    assert_eq!(judge(WRITTEN_BY + 1), Ok(()));
    // The start that wrote it, later ones, and those of a store with another counter.
    for this in [0, 1, 6, 7, 9, 100, u64::MAX] {
        assert_eq!(judge(this), Err(Refusal::NotTheLastStop(7)), "{this}");
    }
    // Nobody can write it, and nothing comes after it.
    let last = row(|values| values[START] = Sql::Integer(i64::MAX));
    let refusal = check::judge(last, &NAME, &start(u64::MAX)).unwrap_err();
    assert_eq!(refusal, Refusal::NotTheLastStop(i64::MAX));
}

/// Every set of what can be wrong with one row.
#[test]
fn of_several_reasons_the_first_in_the_order_of_the_checks_counts() {
    let version = "0.12.0".to_owned();
    let reasons = [
        Refusal::Altered,
        Refusal::NotTheLastStop(3),
        Refusal::OtherEngineVersion(version.clone()),
        Refusal::OtherInstance,
    ];
    for wrong in 0..16_u8 {
        let is_wrong = |which: u8| wrong & (1 << which) != 0;
        let mut row = row(|values| {
            if is_wrong(1) {
                values[START] = Sql::Integer(3);
            }
            if is_wrong(2) {
                values[ENGINE_VERSION] = Sql::Text(version.clone());
            }
            if is_wrong(3) {
                values[..4].clone_from_slice(&name(2).columns());
            }
        });
        if is_wrong(0) {
            row[STATE] = Sql::Blob(b"another state".to_vec());
        }
        let first = reasons.get(wrong.trailing_zeros() as usize);
        assert_eq!(judge(row).err().as_ref(), first, "{wrong:04b}");
    }
}

/// Every bit of it, in a value and in the digest.
#[test]
fn a_row_with_any_one_bit_that_is_another_is_damaged_and_so_is_one_with_a_value_less() {
    let own = row(|_| {});
    assert!(judge(own.clone()).is_ok());
    for column in 0..=VALUES {
        let bytes = match &own[column] {
            Sql::Integer(number) => number.to_le_bytes().to_vec(),
            Sql::Text(text) => text.clone().into_bytes(),
            Sql::Blob(bytes) => bytes.clone(),
            other => panic!("no column of a snapshot has {other:?}"),
        };
        for bit in 0..bytes.len() * 8 {
            let mut bytes = bytes.clone();
            bytes[bit / 8] ^= 1 << (bit % 8);
            let mut row = own.clone();
            row[column] = match &own[column] {
                Sql::Integer(_) => Sql::Integer(i64::from_le_bytes(bytes.try_into().unwrap())),
                // What is no text any more comes out of the store as bytes.
                Sql::Text(_) => String::from_utf8(bytes)
                    .map_or_else(|error| Sql::Blob(error.into_bytes()), Sql::Text),
                _ => Sql::Blob(bytes),
            };
            assert_eq!(judge(row).err(), Some(Refusal::Altered), "{column}, {bit}");
        }
        let left = own[..column].to_vec();
        assert_eq!(judge(left).err(), Some(Refusal::Altered), "{column}");
    }
}

/// Any value that SQLite can hold.
fn any_value() -> impl Strategy<Value = Sql> {
    prop_oneof![
        Just(Sql::Null),
        prop_oneof![any::<i64>(), -2..3_i64].prop_map(Sql::Integer),
        any::<f64>().prop_map(Sql::Real),
        ".{0,70}".prop_map(Sql::Text),
        proptest::collection::vec(any::<u8>(), 0..70).prop_map(Sql::Blob),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Somebody who writes a row by hand can work its digest out too. Such a row can pass, but it does nothing worse.
    #[test]
    fn whatever_is_in_a_row_with_the_right_digest_it_passes_or_is_refused_and_nothing_panics(
        column in 0..VALUES,
        value in any_value(),
    ) {
        let found = judge(row(|values| values[column] = value.clone()));
        // Behind the version of the engine there is only what the caller judges, and the build of the node.
        let can_pass = column > ENGINE_VERSION || value == snapshot(&NAME, b"").0[column];
        prop_assert!(found.is_err() || can_pass, "{:?}", found);
    }
}

/// The digest is right, so only a node could have written it, and none writes this.
#[test]
fn a_value_that_no_node_writes_there_is_damage_whatever_the_digest_says() {
    let (number, text) = (Sql::Integer, |of: &str| Sql::Text(of.to_owned()));
    for (column, value) in [
        (START, Sql::Null),
        (START, text("7")),
        (ENGINE_VERSION, number(13)),
        (7, number(-1)),
        (8, number(-1)),
        (9, text("")),
        (10, number(-1)),
        (11, Sql::Real(1.0)),
        (12, number(2)),
        (SILENCE_LEFT, number(-1)),
        (SILENCE_LEFT, number(900_000_000_001)),
        (SILENCE_LEFT, Sql::Real(9.0)),
        (STATE, text("a state")),
    ] {
        let refusal = judge(row(|values| values[column] = value.clone()));
        assert_eq!(refusal.err(), Some(Refusal::Altered), "{column}: {value:?}");
    }
}

/// Nothing left is zero, and the most is what a node file can give. Without an input that has a check of its own there is no
/// number, and that is another thing than nothing left.
#[test]
fn the_silence_that_was_left_comes_back_as_it_was_and_a_longer_one_as_the_longest() {
    let (nano, longest) = (Duration::from_nanos(1), Duration::from_secs(900));
    for (left, comes_back) in [
        (None, None),
        (Some(Duration::ZERO), Some(Duration::ZERO)),
        (Some(nano), Some(nano)),
        (Some(longest), Some(longest)),
        (Some(longest + nano), Some(longest)),
        (Some(Duration::MAX), Some(longest)),
    ] {
        let last = LastFrame {
            silence_left: left,
            ..last_frame()
        };
        let frame = (12, Duration::from_secs(60));
        let snapshot = Snapshot::of(&NAME, &start(WRITTEN_BY), frame, &last, vec![]);
        let found = snapshot.passes(&NAME, &next_start()).unwrap();
        assert_eq!(found.last_frame().silence_left, comes_back, "{left:?}");
        assert_eq!(found.last_frame().mark, last.mark);
    }
}

/// A refusal takes the version of the row into the log and into an entry of the journal.
#[test]
fn a_version_that_no_engine_can_have_is_damage_from_whatever_start_it_is() {
    let refusal = |version: &str, start| {
        let version = Sql::Text(version.to_owned());
        let row = row(|values| (values[START], values[ENGINE_VERSION]) = (start, version));
        judge(row).err()
    };
    let (seven, three) = (Sql::Integer(7), Sql::Integer(3));
    for version in ["0", "0.12.0", "1.0.0-rc.1+Build-7", &"9".repeat(64)] {
        let other = Refusal::OtherEngineVersion(version.to_owned());
        assert_eq!(refusal(version, seven.clone()), Some(other));
    }
    for version in [
        "",
        &"9".repeat(65),
        &"9".repeat(1_000_000),
        "0.12.0 ",
        "0.12.0\n",
        "\u{1b}[31m0.12.0",
        "0.12.\u{660}",
        "0_12",
    ] {
        for start in [&seven, &three] {
            let is_damaged = refusal(version, start.clone()) == Some(Refusal::Altered);
            assert!(is_damaged, "{:.20?}", version);
        }
    }
    assert_eq!(refusal(&engine_version(), seven), None);
}

/// The digest was worked out apart from this code. Another one for the same row makes every snapshot read as damaged.
#[test]
fn the_digest_of_a_stored_snapshot_is_made_of_the_same_bytes_for_good() {
    let (text, number) = (|of: &str| Sql::Text(of.to_owned()), Sql::Integer);
    let values = [
        text("TST-0001"),
        text("an equipment"),
        Sql::Blob(vec![1; 32]),
        Sql::Blob(vec![2; 32]),
        number(7),
        text("0.13.0"),
        text("0.1.0"),
        number(12),
        number(60_000_000_000),
        text("boot-1"),
        number(61_000_000_000),
        number(-1),
        number(1),
        number(9_000_000_000),
        Sql::Blob(b"a state".to_vec()),
    ];
    let digest = "833166139ae057084f113902a1f5767094d43d24510f809f2f8866be7d1f748e";
    let digest: Digest = digest.parse().unwrap();
    assert_eq!(SNAPSHOTS.sealed(values).last(), Some(blob(&digest)));
}

/// The codes stay for good, and the words are for the log.
#[test]
fn each_refusal_has_its_code_and_says_what_it_found() {
    let refusals = [
        Refusal::NoSnapshot,
        Refusal::Unreadable(StoreError::NoTable),
        Refusal::TooLong(4_194_305),
        Refusal::Altered,
        Refusal::NotTheLastStop(3),
        Refusal::OtherEngineVersion("0.12.0".to_owned()),
        Refusal::OtherInstance,
        Refusal::RefusedByEngine("a reason".to_owned()),
        Refusal::FailedAfterIt("a reason".to_owned()),
    ];
    let no_table = StoreError::NoTable;
    let expected = format!(
        "no_snapshot: there is no snapshot of the instance
damaged: the snapshot cannot be read: {no_table}
damaged: the snapshot is too long: 4194305 bytes
damaged: the snapshot is not as it was stored
not_the_last_stop: the snapshot is from another start, 3
other_engine_version: the snapshot is from the engine 0.12.0
other_instance: the snapshot is of another program or binding
refused_by_engine: the engine refuses the snapshot: a reason
refused_by_engine: no frame after the snapshot was accepted: a reason"
    );
    let said = refusals.map(|refusal| format!("{}: {refusal}", refusal.code()));
    assert_eq!(said.join("\n"), expected);
}
