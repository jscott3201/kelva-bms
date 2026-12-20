//! The ledger on a real file.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::fs;
use std::path::PathBuf;
use std::slice::from_ref;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use proptest::option;
use proptest::prelude::*;

use kelva_base::store::Writer as StoreWriter;

use super::*;
use crate::command::claim::{
    Answered, Attempt, BootId, ClaimState, EndCause, Ending, Failed, Hold, Made, Refusal, Refused,
    Sent, Slot,
};
use crate::command::level::Level;
use crate::command::request::{AskedEnd, PersonName, WriteRequest, Writer};
use crate::point::{PointUnit, Scale, Unit};
use crate::sample::Value;
use crate::text::FieldText;

/// A file of its own for one test. It is deleted with the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("kelva-points-{:016x}", u64::from_ne_bytes(random));
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join("node.db")
    }

    fn store(&self) -> Store {
        Store::open(&self.file()).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn at(seconds: u64) -> MonotonicTime {
    MonotonicTime::from_origin(Duration::from_secs(seconds))
}

fn writer() -> Writer {
    Writer::PersonAsNamed(PersonName::new("Ada").unwrap())
}

/// A claim on the point of this number that waits for the device.
fn claim(number: u8, point: u8) -> Claim {
    let boot = BootId::new("first").unwrap();
    Claim {
        id: ClaimId::mint(UNIX_EPOCH, [number; 10]).unwrap(),
        key: Some(RequestKey::new(&format!("key-{number}")).unwrap()),
        writer: writer(),
        point: PointId::mint(UNIX_EPOCH, [point; 10]).unwrap(),
        level: Level::Operator,
        value: Value::Number(21.0),
        unit: None,
        reason: FieldText::new("it is cold"),
        asked_end: AskedEnd::Default,
        made: Made {
            at: UNIX_EPOCH,
            on_boot_clock: at(1),
            boot: boot.clone(),
            clock_was_trusted: false,
        },
        hold: Some(Hold {
            slot: 8,
            place: "bacnet:1001/2:1/85".to_owned(),
            sent: Value::Number(21.0),
            length: Duration::from_secs(60),
            ends: at(61),
            boot,
            ends_at: None,
        }),
        replaces: None,
        outcome: Outcome::Unknown,
        state: ClaimState::Pending,
        write: Attempt::none(Sent::Unknown),
        ending: None,
        release: Attempt::none(Sent::No),
        release_tries: 0,
        over_at: None,
        is_recorded: true,
    }
}

fn over(claim: Claim) -> Claim {
    Claim {
        state: ClaimState::Over(EndCause::Released),
        over_at: Some(UNIX_EPOCH),
        ..claim
    }
}

fn open(folder: &Folder) -> (Ledger, Vec<Claim>) {
    let (ledger, open) = Ledger::open(&folder.store()).unwrap();
    (ledger, open.into_iter().map(|(claim, _)| claim).collect())
}

#[tokio::test]
async fn what_was_committed_is_there_after_a_crash_and_what_was_refused_is_not() {
    let folder = Folder::new();
    let (mut ledger, found) = open(&folder);
    assert_eq!(found, []);
    ledger.commit(vec![claim(1, 1)], at(1)).await.unwrap();
    // Another claim on the same level of the same point would be a second one in force.
    let refused = ledger.commit(vec![claim(2, 1), claim(3, 2)], at(1)).await;
    let is_not_stored = matches!(refused, Err(ChangeError::NotStored(StoreError::Sqlite(_))));
    assert!(is_not_stored, "{refused:?}");
    drop(ledger);

    let (mut ledger, found) = open(&folder);
    assert_eq!(found, [claim(1, 1)]);
    assert_eq!(ledger.by_id(claim(3, 2).id).await, Ok(None));
    // One takes the place of the other in one step.
    let rows = vec![claim(2, 1), over(claim(1, 1))];
    ledger.commit(rows, at(1)).await.unwrap();
    drop(ledger);
    let (mut ledger, found) = open(&folder);
    assert_eq!(found, [claim(2, 1)]);
    let key = RequestKey::new("key-1").unwrap();
    assert_eq!(ledger.by_key(&key).await, Ok(Some(over(claim(1, 1)))));
}

#[tokio::test]
async fn while_the_file_is_gone_no_claim_is_made_and_ends_are_kept_until_it_is_back() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    ledger.commit(vec![claim(1, 1)], at(1)).await.unwrap();
    let away = folder.0.join("away");
    fs::create_dir(&away).unwrap();
    let files = ["node.db", "node.db-wal", "node.db-shm"];
    for file in files {
        fs::rename(folder.0.join(file), away.join(file)).unwrap();
    }
    let refused = ledger.commit(vec![claim(2, 2)], at(2)).await;
    assert_eq!(refused, Err(ChangeError::NotStored(StoreError::Gone)));
    let view = ledger.view();
    assert_eq!(view.storage_error(), Some(StoreError::Gone));

    // A file that comes in its place is not taken for it.
    fs::write(folder.file(), "").unwrap();
    ledger.record(vec![over(claim(1, 1))], at(3)).await;
    let shown = view.shown(claim(1, 1).id).unwrap();
    assert!(!shown.is_recorded);
    assert_eq!(shown.state, ClaimState::Over(EndCause::Released));
    assert_eq!(view.open_claims(), []);
    assert_eq!(fs::read(folder.file()).unwrap(), b"");

    for file in files {
        fs::rename(away.join(file), folder.0.join(file)).unwrap();
    }
    // Not before the pause is over.
    ledger.retry(at(3)).await;
    assert!(view.shown(claim(1, 1).id).is_some());
    ledger.retry(at(4)).await;
    assert_eq!(view.shown(claim(1, 1).id), None);
    assert_eq!(view.storage_error(), None);
    assert_eq!(view.claim(claim(1, 1).id), Ok(Some(over(claim(1, 1)))));
    drop(ledger);
    assert_eq!(open(&folder).1, []);
}

#[tokio::test]
async fn a_disk_that_is_full_refuses_claims_and_loses_no_end() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    ledger.commit(vec![claim(1, 1)], at(1)).await.unwrap();
    let limit = |ledger: &mut Ledger, pages: i64| {
        let set = format!("PRAGMA max_page_count = {pages}");
        let set = |moment: &Transaction<'_>| Ok(moment.query_row(&set, [], |row| row.get(0))?);
        let writer = ledger.writer.as_mut().unwrap();
        writer.read::<i64, StoreError>(set).unwrap()
    };
    let full = limit(&mut ledger, 1);
    let long = "r".repeat(250);
    let mut refused = 0;
    for number in 2..60 {
        let mut claim = claim(number, number);
        claim.reason = FieldText::new(&long);
        match ledger.commit(vec![claim], at(2)).await {
            Ok(()) => {}
            Err(ChangeError::NotStored(error) | ChangeError::NotKnown(error)) => {
                assert_eq!(error, StoreError::Full);
                refused += 1;
            }
        }
    }
    assert!(refused > 10, "{refused} of {full} pages");
    let now = over(claim(1, 1));
    ledger.record(vec![now.clone()], at(3)).await;
    assert!(limit(&mut ledger, 10_000) >= full);
    ledger.retry(at(9)).await;
    drop(ledger);
    let (mut ledger, _) = open(&folder);
    assert_eq!(ledger.by_id(now.id).await, Ok(Some(now)));
}

#[tokio::test]
async fn what_waits_for_the_storage_is_bounded_and_then_nothing_new_is_taken() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let away = folder.0.join("away");
    fs::rename(folder.file(), &away).unwrap();
    for number in 0..64 {
        assert!(ledger.has_room());
        ledger.record(vec![over(claim(number, 1))], at(1)).await;
    }
    assert!(!ledger.has_room());
    // Without a try: the file is back, and what waits comes first.
    fs::rename(&away, folder.file()).unwrap();
    let refused = ledger.commit(vec![claim(100, 1)], at(1)).await;
    assert_eq!(refused, Err(ChangeError::NotStored(StoreError::Gone)));
    ledger.retry(at(5)).await;
    assert!(ledger.has_room());
    assert_eq!(ledger.commit(vec![claim(100, 1)], at(5)).await, Ok(()));
}

#[tokio::test]
async fn a_key_that_one_claim_gives_up_can_be_taken_by_another_in_the_same_step() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    ledger.commit(vec![claim(9, 1)], at(1)).await.unwrap();
    let mut freed = over(claim(9, 1));
    let key = freed.key.take();
    // It sorts before the one that gives the key up.
    let mut taker = over(claim(1, 1));
    taker.key.clone_from(&key);
    ledger
        .commit(vec![taker.clone(), freed], at(1))
        .await
        .unwrap();
    assert_eq!(ledger.by_key(&key.unwrap()).await, Ok(Some(taker)));
}

/// Two ledgers cannot both give one key to a claim, whatever each of them had read before.
#[tokio::test]
async fn a_key_that_somebody_else_stored_meanwhile_keeps_a_claim_from_being_made() {
    let folder = Folder::new();
    let ((mut one, _), (mut other, _)) = (open(&folder), open(&folder));
    let key = claim(1, 1).key;
    assert_eq!(other.by_key(key.as_ref().unwrap()).await, Ok(None));
    one.commit(vec![claim(1, 1)], at(1)).await.unwrap();
    let second = Claim { key, ..claim(2, 2) };
    let refused = other.commit(vec![second.clone(), claim(3, 3)], at(1)).await;
    let is_not_stored = matches!(refused, Err(ChangeError::NotStored(StoreError::Sqlite(_))));
    assert!(is_not_stored, "{refused:?}");
    for id in [second.id, claim(3, 3).id] {
        assert_eq!(one.by_id(id).await, Ok(None));
    }
}

/// From here on the last step of every change of the claims fails.
const FAIL_AT_THE_END: &str = "\
    CREATE TEMP TABLE one (x INTEGER PRIMARY KEY); \
    CREATE TEMP TABLE two (x REFERENCES one (x) DEFERRABLE INITIALLY DEFERRED); \
    CREATE TEMP TRIGGER made AFTER INSERT ON main.points_claim \
        BEGIN INSERT INTO two VALUES (7); END; \
    CREATE TEMP TRIGGER changed AFTER UPDATE ON main.points_claim \
        BEGIN INSERT INTO two VALUES (7); END";

#[tokio::test]
async fn a_claim_of_which_nobody_knows_gives_its_key_back_whether_it_was_stored_or_not() {
    for was_stored in [true, false] {
        let folder = Folder::new();
        let (mut ledger, _) = open(&folder);
        let writer = ledger.writer.as_mut().unwrap();
        let batch = |statements: &str, writer: &mut StoreWriter| {
            let done = writer.change::<_, StoreError>(|all| Ok(all.execute_batch(statements)?));
            done.unwrap();
        };
        batch(FAIL_AT_THE_END, writer);
        let failed = ledger.commit(vec![claim(1, 1)], at(1)).await;
        assert!(
            matches!(failed, Err(ChangeError::NotKnown(_))),
            "{failed:?}"
        );
        assert!(ledger.view().storage_error().is_some());
        let writer = ledger.writer.as_mut().unwrap();
        batch("DROP TRIGGER made; DROP TRIGGER changed", writer);
        if was_stored {
            let stored = writer.change(|change| row::put(change, &claim(1, 1)));
            stored.unwrap();
        }

        // It was not carried out, and the disk is not tried again at once.
        let key = claim(1, 1).key.unwrap();
        let refused = Claim {
            key: None,
            ..over(claim(1, 1))
        };
        ledger.record(vec![refused.clone()], at(1)).await;
        assert!(!ledger.view().shown(refused.id).unwrap().is_recorded);
        assert_eq!(ledger.by_key(&key).await, Ok(None));
        // The same request again.
        let again = Claim {
            key: Some(key.clone()),
            ..claim(2, 1)
        };
        ledger.commit(vec![again.clone()], at(1)).await.unwrap();
        drop(ledger);
        let (mut ledger, found) = open(&folder);
        assert_eq!(found, from_ref(&again));
        assert_eq!(ledger.by_key(&key).await, Ok(Some(again)));
        assert_eq!(ledger.by_id(refused.id).await, Ok(Some(refused)));
    }
}

#[test]
fn what_a_device_reports_as_no_number_is_read_back_to_the_last_bit() {
    let connection = Connection::open_in_memory().unwrap();
    connection.execute_batch(SHAPE.table).unwrap();
    for (_, index) in SHAPE.indexes {
        connection.execute_batch(index).unwrap();
    }
    for bits in [0x7FF8_0000_0000_0001, 0xFFF8_0000_0000_0000_u64] {
        let mut claim = claim(1, 1);
        claim.write.after = Some(Slot::Holds(Value::Number(f64::from_bits(bits))));
        row::put(&connection, &claim).unwrap();
        let found = find(&connection, row::SELECT_BY_ID, &claim.id.to_string());
        let found = found.unwrap().unwrap().write.after;
        let Some(Slot::Holds(Value::Number(found))) = found else {
            panic!("{found:?}");
        };
        assert_eq!(found.to_bits(), bits);
    }
}

#[test]
fn a_claim_that_is_not_over_and_cannot_be_read_keeps_the_ledger_closed() {
    let change = |change: &str| {
        let folder = Folder::new();
        let store = folder.store();
        let mut writer = store.writer(&[SHAPE]).unwrap();
        writer
            .change(|change| row::put(change, &claim(1, 1)))
            .unwrap();
        let change = format!("UPDATE points_claim SET {change}");
        let changed = writer.change::<_, StoreError>(|all| Ok(all.execute(&change, [])?));
        // The table refuses some of them itself.
        (changed.is_ok(), Ledger::open(&store).map(|_| ()))
    };
    let damaged = |column| {
        Err(LedgerError::Unreadable {
            sequence: 1,
            column,
        })
    };
    for (damage, column) in [
        ("claim = 'cl_no'", "claim"),
        ("point = ''", "point"),
        ("level = 'boss'", "level"),
        ("value = '21'", "value"),
        ("sent_value = 'number:'", "sent_value"),
        // It would not be known which one.
        ("sent_value = 'number:NaN'", "sent_value"),
        // This one is a number.
        ("sent_value = 'bits:3ff0000000000000'", "sent_value"),
        ("length_ns = NULL", "length_ns"),
        ("length_ns = -1", "length_ns"),
        ("ends_boot_ns = -5", "ends_boot_ns"),
        ("ends_in_boot = ''", "ends_in_boot"),
        ("write_after = 'full'", "write_after"),
        ("write_answer = 'maybe'", "write_answer"),
        ("unit = 'DEG_C'", "scale"),
        ("writer = ''", "writer"),
        ("replaces = 'cl_no'", "replaces"),
        ("state = 'shadowed'", "state_shadowed_by"),
        ("outcome = 'failed'", "outcome_code"),
        (
            "asked_length_ns = 1, asked_end_utc_us = 1",
            "asked_end_utc_us",
        ),
    ] {
        assert_eq!(change(damage), (true, damaged(column)), "{damage}");
    }
    // It names a claim that is not there.
    let other = claim(7, 7).id;
    let lost = change(&format!("replaces = '{other}'"));
    assert_eq!(lost, (true, damaged("replaces")));
    for impossible in [
        "state = 'running'",
        "slot = 0",
        "slot = NULL",
        "place = NULL",
        "ends_boot_ns = NULL",
        "state = 'refused'",
        "state = 'over'",
        "state = 'ending'",
        "outcome = 'refused'",
        "write_sent = 'maybe'",
        "clock_trusted = 2",
    ] {
        assert_eq!(change(impossible), (false, Ok(())), "{impossible}");
    }
}

fn any_text() -> impl Strategy<Value = FieldText> {
    any::<String>().prop_map(|text| FieldText::new(FieldText::new(&text).as_str()))
}

fn any_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<f64>().prop_map(Value::Number),
        Just(Value::Number(f64::INFINITY)),
        any::<bool>().prop_map(Value::Boolean),
        any::<u64>().prop_map(Value::Multistate),
        any_text().prop_map(Value::Text),
    ]
}

fn any_time() -> impl Strategy<Value = SystemTime> {
    let micros = -4_000_000_000_000_000_i64..4_000_000_000_000_000;
    micros.prop_map(|micros| {
        let distance = Duration::from_micros(micros.unsigned_abs());
        if micros < 0 {
            UNIX_EPOCH - distance
        } else {
            UNIX_EPOCH + distance
        }
    })
}

fn any_length() -> impl Strategy<Value = Duration> {
    (0..=i64::MAX.unsigned_abs()).prop_map(Duration::from_nanos)
}

fn any_slot() -> impl Strategy<Value = Slot> {
    prop_oneof![
        Just(Slot::Empty),
        Just(Slot::Unreadable),
        any_value().prop_map(Slot::Holds),
    ]
}

fn any_attempt() -> impl Strategy<Value = Attempt> {
    let answer = prop_oneof![
        Just(Answered::Accepted),
        Just(Answered::Nothing),
        any::<String>().prop_map(Answered::Refused),
    ];
    (
        proptest::sample::select(Sent::ALL.to_vec()),
        option::of(answer),
        option::of(any_slot()),
        option::of(any_slot()),
        option::of(1..=16_u8),
    )
        .prop_map(|(sent, answer, before, after, in_control)| Attempt {
            sent,
            answer,
            before,
            after,
            in_control,
        })
}

/// What is the same in every claim, whatever became of it.
fn any_claim() -> impl Strategy<Value = Claim> {
    let cause = || proptest::sample::select(EndCause::ALL.to_vec());
    let rule = proptest::sample::select(Refusal::ALL.to_vec());
    let outcome_and_state = prop_oneof![
        (rule, any::<String>()).prop_map(|(rule, text)| {
            let refused = Outcome::Refused(Refused { rule, text });
            (refused, ClaimState::Refused)
        }),
        (cause(), any::<String>(), cause()).prop_map(|(cause, text, over)| {
            let failed = Outcome::Failed(Failed { cause, text });
            (failed, ClaimState::Over(over))
        }),
        (1..=16_u8, 1..=16_u8).prop_map(|(was, is)| {
            (
                Outcome::Shadowed { by: was },
                ClaimState::Shadowed { by: is },
            )
        }),
        Just((Outcome::Unknown, ClaimState::Pending)),
        Just((Outcome::Applied, ClaimState::Unconfirmed)),
        Just((Outcome::Applied, ClaimState::Applied)),
        any::<bool>()
            .prop_map(|is_abandoned| (Outcome::Applied, ClaimState::Ending { is_abandoned })),
    ];
    let asked_end = prop_oneof![
        Just(AskedEnd::Default),
        any_length().prop_map(AskedEnd::After),
        any_time().prop_map(AskedEnd::At),
    ];
    let unit = option::of(prop_oneof![Just(Scale::Absolute), Just(Scale::Difference)]);
    let ending = (cause(), any_time(), any::<bool>(), option::of(any_text())).prop_map(
        |(cause, at, is_a_person, reason)| Ending {
            cause,
            at,
            by: is_a_person.then(writer),
            reason,
        },
    );
    let basics = (any_value(), unit, any_text(), asked_end, any::<bool>());
    let times = (
        any_time(),
        any_length(),
        any_length(),
        option::of(any_time()),
    );
    (
        outcome_and_state,
        basics,
        times,
        any_attempt(),
        any_attempt(),
        ending,
        any_value(),
        any::<u32>(),
        proptest::sample::select(Level::ALL.to_vec()),
    )
        .prop_map(
            |(stands, basics, times, write, release, ending, sent, tries, level)| {
                let (outcome, state) = stands;
                let (value, scale, reason, asked_end, clock_was_trusted) = basics;
                let (time, instant, length, ends_at) = times;
                let mut claim = claim(1, 1);
                let needs_an_ending = matches!(state, ClaimState::Ending { .. });
                claim.ending = (needs_an_ending || tries % 2 == 0).then_some(ending);
                claim.value = value;
                claim.level = level;
                claim.unit = scale.map(|scale| PointUnit {
                    unit: Unit::DegreesCelsius,
                    scale,
                });
                claim.reason = reason;
                claim.asked_end = asked_end;
                claim.made.at = time;
                claim.made.on_boot_clock = MonotonicTime::from_origin(instant);
                claim.made.clock_was_trusted = clock_was_trusted;
                let hold = claim.hold.as_mut().unwrap();
                hold.sent = sent;
                hold.length = length;
                hold.ends_at = ends_at;
                if state == ClaimState::Refused && tries % 3 == 0 {
                    claim.hold = None;
                }
                claim.over_at = matches!(state, ClaimState::Over(_)).then_some(time);
                claim.replaces =
                    (tries % 5 == 0).then(|| ClaimId::mint(UNIX_EPOCH, [2; 10]).unwrap());
                claim.outcome = outcome;
                claim.state = state;
                claim.write = write;
                claim.release = release;
                claim.release_tries = tries;
                claim
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn every_claim_is_read_back_as_it_was_stored(first in any_claim(), then in any_claim()) {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(SHAPE.table).unwrap();
        for (_, index) in SHAPE.indexes {
            connection.execute_batch(index).unwrap();
        }
        // The second goes over the first, whatever that was.
        for claim in [first, then] {
            row::put(&connection, &claim).unwrap();
            let found = find(&connection, row::SELECT_BY_ID, &claim.id.to_string());
            prop_assert_eq!(found, Ok(Some(claim)));
        }
        let rows = "SELECT count(*) FROM points_claim";
        let rows: i64 = connection.query_row(rows, [], |row| row.get(0)).unwrap();
        prop_assert_eq!(rows, 1);
    }

    #[test]
    fn a_request_is_the_same_only_if_it_asks_for_the_same(claim in any_claim(), other in any_claim()) {
        let request = |claim: &Claim| WriteRequest {
            key: RequestKey::new("any").unwrap(),
            writer: claim.writer.clone(),
            point: claim.point,
            level: claim.level,
            value: claim.value.clone(),
            unit: claim.unit,
            reason: claim.reason.clone(),
            end: claim.asked_end,
        };
        prop_assert!(is_same_request(&claim, &request(&claim)));
        let asks_the_same = request(&claim) == request(&other);
        prop_assert_eq!(is_same_request(&claim, &request(&other)), asks_the_same);
    }
}

#[test]
fn a_request_for_what_is_no_number_is_the_same_as_itself() {
    let mut claim = claim(1, 1);
    claim.value = Value::Number(f64::NAN);
    claim.asked_end = normal_end(AskedEnd::After(Duration::MAX));
    let request = WriteRequest {
        key: RequestKey::new("any").unwrap(),
        writer: claim.writer.clone(),
        point: claim.point,
        level: claim.level,
        value: Value::Number(f64::NAN),
        unit: None,
        reason: claim.reason.clone(),
        end: AskedEnd::After(Duration::MAX),
    };
    assert!(is_same_request(&claim, &request));
}
