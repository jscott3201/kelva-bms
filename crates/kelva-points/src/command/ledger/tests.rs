//! The ledger on a real file.
//!
//! Most tests start with Tokio's clock paused, so no call to the disk is given up, however long a busy machine takes for it.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod busy_store;
mod rows;
mod slow_disk;

use std::fs;
use std::path::PathBuf;
use std::slice::from_ref;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::{BootId, SimulatedClock};
use kelva_base::store::Writer as StoreWriter;

use super::*;
use crate::command::claim::{
    Answered, Attempt, ClaimState, EndCause, Ending, Failed, Hold, Made, Refusal, Refused, Sent,
    Slot, UnderWay,
};
use crate::command::level::Level;
use crate::command::request::{AskedEnd, PersonName, WriteRequest, Writer};
use crate::point::{PointUnit, Scale, Unit};
use crate::sample::Value;
use crate::text::FieldText;

/// A file of its own for one test, which is deleted with it, and the clock of the machine.
struct Folder(PathBuf, SimulatedClock);

impl Folder {
    fn new() -> Self {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("kelva-points-{:016x}", u64::from_ne_bytes(random));
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path, SimulatedClock::starting_at(UNIX_EPOCH))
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
        under_way: None,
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
    let (ledger, open) =
        Ledger::open(&folder.store(), folder.1.clock(), Heartbeat::default()).unwrap();
    assert_eq!(ledger.view().unreadable_claims(), []);
    (ledger, open.into_iter().map(|(claim, _)| claim).collect())
}

/// A claim that is over counts for as long as the disk does not have that.
#[test]
fn the_claims_take_as_much_more_as_there_are_and_as_their_texts_are_longer_and_hold_no_store() {
    let folder = Folder::new();
    let (ledger, _) = open(&folder);
    let view = ledger.view();
    let takes = view.footprint();
    assert_eq!(takes.bytes(), 0);
    view.show(&[claim(1, 1)], true);
    let one = takes.bytes();
    // The command path has the claim and room for the one before it, and the ledger shows a copy.
    let sizes = 3 * size_of::<Claim>()..4 * size_of::<Claim>();
    assert!(sizes.contains(&(one as usize)), "{one}");
    view.show(&[claim(2, 2), claim(3, 3)], true);
    assert_eq!(takes.bytes(), 3 * one);
    let mut longer = claim(3, 3);
    let mut takes_more = |change: fn(&mut Claim), more: u64| {
        let before = takes.bytes();
        change(&mut longer);
        view.show(from_ref(&longer), true);
        assert_eq!(takes.bytes(), before + more);
    };
    takes_more(|it| it.reason = FieldText::new("it is cold in here"), 8);
    // The ledger has these for itself.
    takes_more(|it| it.key = Some(RequestKey::new("key-34").unwrap()), 2);
    takes_more(|it| it.hold.as_mut().unwrap().place.push_str(" up"), 2 * 3);
    takes_more(|it| it.value = Value::Text(FieldText::new("auto")), 16 + 4);
    let text = |it: &mut Claim| it.hold.as_mut().unwrap().sent = it.value.clone();
    takes_more(text, 16 + 4);
    let before = takes.bytes();
    view.show(&[over(longer.clone())], false);
    assert_eq!(takes.bytes(), before);
    view.show(&[over(longer)], true);
    assert_eq!(takes.bytes(), 2 * one);

    let log = folder.0.join("node.db-wal");
    assert!(log.exists());
    drop((ledger, view));
    assert!(!log.exists(), "whoever counts keeps the store open");
    assert_eq!(takes.bytes(), 0);
}

/// A claim that is about to end, in which each of the 18 texts that it can have is this long.
fn with_every_text(length: usize, outcome: fn(String) -> Outcome) -> Claim {
    let raw = "x".repeat(length);
    let (text, boot) = (FieldText::new(&raw), BootId::new(&raw).unwrap());
    let (value, by) = (Value::Text(text.clone()), PersonName::new(&raw).unwrap());
    let by = Writer::PersonAsNamed(by);
    let attempt = Attempt {
        answer: Some(Answered::Refused(raw.clone())),
        before: Some(Slot::Holds(value.clone())),
        after: Some(Slot::Holds(value.clone())),
        ..Attempt::none(Sent::Yes)
    };
    let mut claim = claim(1, 1);
    claim.made.boot = boot.clone();
    claim.hold = claim.hold.map(|hold| Hold {
        place: raw.clone(),
        sent: value.clone(),
        boot: boot.clone(),
        ..hold
    });
    Claim {
        key: Some(RequestKey::new(&raw).unwrap()),
        writer: by.clone(),
        value,
        reason: text.clone(),
        outcome: outcome(raw),
        state: ClaimState::Ending {
            is_abandoned: false,
        },
        write: attempt.clone(),
        ending: Some(Ending {
            cause: EndCause::Released,
            at: UNIX_EPOCH,
            by: Some(by),
            reason: Some(text),
        }),
        under_way: Some(UnderWay::begins(boot, at(1))),
        release: attempt,
        ..claim
    }
}

/// Where each text of a claim is that has [every one](with_every_text): the ten that count once, and the eight others.
fn places(claim: &Claim) -> ([*const u8; 10], [*const u8; 8]) {
    let text = |text: &FieldText| text.as_str().as_ptr();
    let value = |value: &Value| match value {
        Value::Text(it) => text(it),
        other => panic!("{other:?}"),
    };
    let slot = |slot: &Option<Slot>| match slot {
        Some(Slot::Holds(it)) => value(it),
        other => panic!("{other:?}"),
    };
    let answer = |attempt: &Attempt| match &attempt.answer {
        Some(Answered::Refused(it)) => it.as_ptr(),
        other => panic!("{other:?}"),
    };
    let (Outcome::Refused(Refused { text: why, .. }) | Outcome::Failed(Failed { text: why, .. })) =
        &claim.outcome
    else {
        panic!("{:?}", claim.outcome);
    };
    let (write, release) = (&claim.write, &claim.release);
    let (hold, ending) = (claim.hold.as_ref().unwrap(), claim.ending.as_ref().unwrap());
    let by = ending.by.as_ref().unwrap();
    let shared = [
        claim.writer.name().reveal_personal().as_ptr(),
        value(&claim.value),
        text(&claim.reason),
        value(&hold.sent),
        by.name().reveal_personal().as_ptr(),
        text(ending.reason.as_ref().unwrap()),
        slot(&write.before),
        slot(&write.after),
        slot(&release.before),
        slot(&release.after),
    ];
    let cloned = [
        claim.key.as_ref().unwrap().as_str().as_ptr(),
        claim.made.boot.as_str().as_ptr(),
        hold.place.as_ptr(),
        hold.boot.as_str().as_ptr(),
        claim.under_way.as_ref().unwrap().boot.as_str().as_ptr(),
        why.as_ptr(),
        answer(write),
        answer(release),
    ];
    (shared, cloned)
}

#[test]
fn every_text_of_a_claim_counts_and_the_ten_that_the_ledger_shares_with_the_command_path_count_once()
 {
    let folder = Folder::new();
    let (ledger, _) = open(&folder);
    let view = ledger.view();
    let refused = |text| {
        Outcome::Refused(Refused {
            rule: Refusal::NotCommandable,
            text,
            try_again_in: None,
            altered_table: None,
        })
    };
    let failed = |text| {
        Outcome::Failed(Failed {
            cause: EndCause::WriteFailed,
            text,
        })
    };
    for outcome in [refused as fn(String) -> Outcome, failed] {
        let [short, long] = [10, 60].map(|length| {
            let held = with_every_text(length, outcome);
            view.show(from_ref(&held), true);
            let (shared, own) = places(&held);
            let (shown, others) = places(&lock(&view.shown).claims[&held.id]);
            assert_eq!(shared, shown);
            assert!(own.iter().zip(&others).all(|(own, other)| own != other));
            view.footprint().bytes()
        });
        // The command path and the ledger have eight more each.
        assert_eq!(long - short, (10 + 2 * 8) * 50);
    }
}

/// What `ledger` has of a claim, also of one that is over.
fn look_up(ledger: &Ledger, id: ClaimId) -> Result<Option<Claim>, LedgerError> {
    ledger.view().reader().unwrap().claim(id)
}

/// The connection of `ledger`, which no call uses.
fn connection(ledger: &mut Ledger) -> &mut StoreWriter {
    match &mut ledger.disk {
        Disk::Free(writer) => writer,
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn what_was_committed_is_there_after_a_crash_and_what_was_refused_is_not() {
    let folder = Folder::new();
    let (mut ledger, found) = open(&folder);
    assert_eq!(found, []);
    ledger.commit(vec![claim(1, 1)]).await.unwrap();
    // Another claim on the same point would be a second one in force, whatever its level.
    for level in [Level::Operator, Level::Demand] {
        let second = Claim {
            level,
            ..claim(2, 1)
        };
        let refused = ledger.commit(vec![second, claim(3, 2)]).await;
        let is_not_stored = matches!(refused, Err(ChangeError::NotStored(StoreError::Sqlite(_))));
        assert!(is_not_stored, "{refused:?}");
        folder.1.advance(LONGEST_PAUSE);
    }
    drop(ledger);

    let (mut ledger, found) = open(&folder);
    assert_eq!(found, [claim(1, 1)]);
    assert_eq!(look_up(&ledger, claim(3, 2).id), Ok(None));
    // One takes the place of the other in one step.
    let rows = vec![claim(2, 1), over(claim(1, 1))];
    ledger.commit(rows).await.unwrap();
    drop(ledger);
    let (mut ledger, found) = open(&folder);
    assert_eq!(found, [claim(2, 1)]);
    let key = RequestKey::new("key-1").unwrap();
    assert_eq!(ledger.by_key(&key).await, Ok(Some(over(claim(1, 1)))));
}

#[tokio::test(start_paused = true)]
async fn while_the_file_is_gone_no_claim_is_made_and_ends_are_kept_until_it_is_back() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    ledger.commit(vec![claim(1, 1)]).await.unwrap();
    let reader = ledger.view().reader().unwrap();
    let away = folder.0.join("away");
    fs::create_dir(&away).unwrap();
    let files = ["node.db", "node.db-wal", "node.db-shm"];
    for file in files {
        fs::rename(folder.0.join(file), away.join(file)).unwrap();
    }
    let refused = ledger.commit(vec![claim(2, 2)]).await;
    assert_eq!(refused, Err(ChangeError::NotStored(StoreError::Gone)));
    let view = ledger.view();
    assert_eq!(view.storage_error(), Some(StoreError::Gone));

    // A file that comes in its place is not taken for it.
    fs::write(folder.file(), "").unwrap();
    ledger.record(vec![over(claim(1, 1))]).await;
    let shown = view.shown(claim(1, 1).id).unwrap();
    assert!(!shown.is_recorded);
    assert_eq!(shown.state, ClaimState::Over(EndCause::Released));
    assert_eq!(view.open_claims(), []);
    assert_eq!(fs::read(folder.file()).unwrap(), b"");

    for file in files {
        fs::rename(away.join(file), folder.0.join(file)).unwrap();
    }
    // Not before the pause is over.
    ledger.retry().await;
    assert!(view.shown(claim(1, 1).id).is_some());
    folder.1.advance(FIRST_PAUSE);
    ledger.retry().await;
    assert_eq!(view.shown(claim(1, 1).id), None);
    assert_eq!(view.storage_error(), None);
    assert_eq!(reader.claim(claim(1, 1).id), Ok(Some(over(claim(1, 1)))));
    drop(ledger);
    assert_eq!(open(&folder).1, []);
}

#[tokio::test(start_paused = true)]
async fn a_disk_that_is_full_refuses_claims_and_loses_no_end() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    ledger.commit(vec![claim(1, 1)]).await.unwrap();
    let limit = |ledger: &mut Ledger, pages: i64| {
        let set = format!("PRAGMA max_page_count = {pages}");
        let set = |moment: &Transaction<'_>| Ok(moment.query_row(&set, [], |row| row.get(0))?);
        connection(ledger).read::<i64, StoreError>(set).unwrap()
    };
    let full = limit(&mut ledger, 1);
    let long = "r".repeat(250);
    let mut refused = 0;
    for number in 2..60 {
        let mut claim = claim(number, number);
        claim.reason = FieldText::new(&long);
        match ledger.commit(vec![claim]).await {
            Ok(()) => {}
            Err(ChangeError::NotStored(error) | ChangeError::NotKnown(error)) => {
                assert_eq!(error, StoreError::Full);
                refused += 1;
            }
        }
        folder.1.advance(LONGEST_PAUSE);
    }
    assert!(refused > 10, "{refused} of {full} pages");
    let now = over(claim(1, 1));
    ledger.record(vec![now.clone()]).await;
    assert!(limit(&mut ledger, 10_000) >= full);
    folder.1.advance(LONGEST_PAUSE);
    ledger.retry().await;
    drop(ledger);
    let (ledger, _) = open(&folder);
    assert_eq!(look_up(&ledger, now.id), Ok(Some(now)));
}

#[tokio::test(start_paused = true)]
async fn what_waits_for_the_storage_is_bounded_and_then_nothing_new_is_taken() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let away = folder.0.join("away");
    fs::rename(folder.file(), &away).unwrap();
    for number in 0..64 {
        assert!(ledger.has_room());
        ledger.record(vec![over(claim(number, 1))]).await;
    }
    assert!(!ledger.has_room());
    // Without a try, also after the pause: the file is back, and what waits comes first.
    fs::rename(&away, folder.file()).unwrap();
    folder.1.advance(FIRST_PAUSE);
    assert!(ledger.may_ask());
    let refused = ledger.commit(vec![claim(100, 1)]).await;
    assert_eq!(refused, Err(ChangeError::NotStored(StoreError::Gone)));
    ledger.retry().await;
    assert!(ledger.has_room());
    assert_eq!(ledger.commit(vec![claim(100, 1)]).await, Ok(()));
}

#[tokio::test(start_paused = true)]
async fn a_key_that_one_claim_gives_up_can_be_taken_by_another_in_the_same_step() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    ledger.commit(vec![claim(9, 1)]).await.unwrap();
    let mut freed = over(claim(9, 1));
    let key = freed.key.take();
    // It sorts before the one that gives the key up.
    let mut taker = over(claim(1, 1));
    taker.key.clone_from(&key);
    ledger.commit(vec![taker.clone(), freed]).await.unwrap();
    assert_eq!(ledger.by_key(&key.unwrap()).await, Ok(Some(taker)));
}

/// Two ledgers cannot both give one key to a claim, whatever each of them had read before.
#[tokio::test(start_paused = true)]
async fn a_key_that_somebody_else_stored_meanwhile_keeps_a_claim_from_being_made() {
    let folder = Folder::new();
    let ((mut one, _), (mut other, _)) = (open(&folder), open(&folder));
    let key = claim(1, 1).key;
    assert_eq!(other.by_key(key.as_ref().unwrap()).await, Ok(None));
    one.commit(vec![claim(1, 1)]).await.unwrap();
    let second = Claim { key, ..claim(2, 2) };
    let refused = other.commit(vec![second.clone(), claim(3, 3)]).await;
    let is_not_stored = matches!(refused, Err(ChangeError::NotStored(StoreError::Sqlite(_))));
    assert!(is_not_stored, "{refused:?}");
    for id in [second.id, claim(3, 3).id] {
        assert_eq!(look_up(&one, id), Ok(None));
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

#[tokio::test(start_paused = true)]
async fn a_claim_of_which_nobody_knows_gives_its_key_back_whether_it_was_stored_or_not() {
    for was_stored in [true, false] {
        let folder = Folder::new();
        let (mut ledger, _) = open(&folder);
        let batch = |statements: &str, writer: &mut StoreWriter| {
            let done = writer.change::<_, StoreError>(|all| Ok(all.execute_batch(statements)?));
            done.unwrap();
        };
        batch(FAIL_AT_THE_END, connection(&mut ledger));
        let failed = ledger.commit(vec![claim(1, 1)]).await;
        assert!(
            matches!(failed, Err(ChangeError::NotKnown(_))),
            "{failed:?}"
        );
        assert!(ledger.view().storage_error().is_some());
        let writer = connection(&mut ledger);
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
        ledger.record(vec![refused.clone()]).await;
        assert!(!ledger.view().shown(refused.id).unwrap().is_recorded);
        assert_eq!(ledger.by_key(&key).await, Ok(None));
        // The same request again, after the pause.
        folder.1.advance(FIRST_PAUSE);
        let again = Claim {
            key: Some(key.clone()),
            ..claim(2, 1)
        };
        ledger.commit(vec![again.clone()]).await.unwrap();
        drop(ledger);
        let (mut ledger, found) = open(&folder);
        assert_eq!(found, from_ref(&again));
        assert_eq!(ledger.by_key(&key).await, Ok(Some(again)));
        assert_eq!(look_up(&ledger, refused.id), Ok(Some(refused)));
    }
}
