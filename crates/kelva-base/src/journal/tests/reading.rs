//! That whoever follows the journal gets every entry that can be read, once and in order, and hears of every other.

mod damaged;
mod disk;
mod marks;
mod order;
mod replaced;

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use super::*;
use crate::clock::MonotonicTime;
use crate::id::{ApplicationId, JournalId, kind};

fn reader(folder: &Folder) -> Reader {
    Reader::open(&folder.file(), "base").unwrap()
}

/// At most so many entries.
fn at_most(limit: usize) -> NonZeroUsize {
    NonZeroUsize::new(limit).unwrap()
}

/// The place after this entry of the journal that [`stored`] makes.
fn after(sequence: u64) -> Cursor {
    Cursor {
        journal: id(9),
        after: sequence,
    }
}

/// The numbers of some entries.
fn numbers(entries: &[StoredEntry]) -> Vec<u64> {
    entries.iter().map(|entry| entry.sequence).collect()
}

/// What somebody hears who follows the journal.
#[derive(Debug, Default, PartialEq, Eq)]
struct Followed {
    entries: Vec<StoredEntry>,
    /// The number and the kind of each damage, and the number from which it says to go on.
    damaged: Vec<(i64, Damage, u64)>,
}

/// Follows the journal from `cursor` to its end by pages of this many entries, and goes on after each damage.
fn follow(reader: &Reader, mut cursor: Cursor, limit: usize) -> Followed {
    let mut followed = Followed::default();
    let mut is_to_be_damaged = false;
    loop {
        match reader.page(cursor, at_most(limit)) {
            Ok(page) => {
                assert!(!is_to_be_damaged, "after {cursor:?}");
                assert!(page.entries.len() <= limit);
                let next = cursor.after + 1;
                let last = cursor.after + page.entries.len() as u64;
                assert_eq!(
                    numbers(&page.entries),
                    (next..=last).collect::<Vec<_>>(),
                    "a gap or a repeat"
                );
                cursor = after(last);
                assert_eq!(page.cursor, cursor);
                followed.entries.extend(page.entries);
                assert_eq!(page.end == PageEnd::Newest, page.newest == last);
                if page.end == PageEnd::Newest {
                    return followed;
                }
                assert!(last >= next, "nothing, and not at the end");
                is_to_be_damaged = page.end == PageEnd::Damage;
            }
            Err(NoPage::Damaged { broken, go_on }) => {
                is_to_be_damaged = false;
                assert_eq!(broken.sequence.unsigned_abs(), cursor.next_sequence());
                assert!(go_on.after > cursor.after, "again from {go_on:?}");
                let damaged = (broken.sequence, broken.how, go_on.next_sequence());
                followed.damaged.push(damaged);
                cursor = go_on;
            }
            Err(error) => panic!("after {cursor:?}: {error}"),
        }
    }
}

#[test]
fn every_field_of_an_entry_comes_back() {
    let folder = stored(&[full(), bare()]);
    let entries = follow(&reader(&folder), after(0), 9).entries;
    let seconds = |number| UNIX_EPOCH + Duration::from_secs(number);
    let expected = StoredEntry {
        sequence: 1,
        civil: seconds(100),
        clock_trusted: false,
        boot: BootId::new("boot-1").unwrap(),
        monotonic: MonotonicTime::from_origin(Duration::ZERO),
        recorded_late: false,
        start: Some(7),
        is_first_of_start: true,
        source: Some(seconds(90)),
        kind: "base.example.seen".into(),
        operation: Some("points.command".into()),
        actor: Actor {
            who: Who::Agent {
                id: id(4),
                name: Name::new("Tuner").unwrap(),
                sponsor: Some(id(5)),
            },
            session: Some(Mark::new("token-1").unwrap()),
            origin: Some(Personal::new(Mark::new("10.0.0.7").unwrap())),
        },
        subject: Subject::of(id::<kind::Point>(1)),
        others: vec![
            Subject::of(id::<kind::Device>(3)),
            Subject::of(id::<kind::Equipment>(2)),
        ],
        outcome: Some(Outcome::Refused("out_of_range".into())),
        body: r#"{"asked":21.5}"#.into(),
    };
    let nothing = StoredEntry {
        sequence: 2,
        start: None,
        is_first_of_start: false,
        source: None,
        operation: None,
        actor: Who::AtTheDevice.into(),
        subject: Subject::of(id::<kind::Device>(3)),
        others: Vec::new(),
        outcome: None,
        body: "{}".into(),
        ..expected.clone()
    };
    assert_eq!(entries, [expected, nothing]);
}

/// Each of the four is told apart from the others by its two answers.
#[test]
fn an_entry_says_whether_it_was_stored_late_and_whether_its_clock_was_trusted() {
    let folder = stored(&[]);
    let (_store, mut writer) = open(&folder);
    let all = [(false, false), (true, false), (false, true), (true, true)];
    for (is_late, is_trusted) in all {
        let entry = altered(|act| act.stamp.clock_trusted = is_trusted).unwrap();
        let store = if is_late { append_late } else { append };
        writer.change(|change| store(change, &entry)).unwrap();
    }
    let entries = follow(&reader(&folder), after(0), 9).entries;
    let found = entries.iter();
    let found = found.map(|entry| (entry.recorded_late, entry.clock_trusted));
    assert_eq!(found.collect::<Vec<_>>(), all);
}

/// Whoever has the stamps keeps no answer from when it got them.
#[test]
fn a_stamp_has_the_trust_in_the_clock_at_the_moment_of_its_act() {
    let trust = SimulatedTrust::untrusted();
    let boot = BootId::new("boot-1").unwrap();
    let stamps = Stamps::new(stamps().0.clock(), trust.trust(), boot, None).unwrap();
    assert!(!stamps.now().clock_trusted);
    trust.set(SimulatedTrust::trusted().trust().now());
    assert!(stamps.now().clock_trusted);
}

/// The clock is 20 minutes fast. The time service puts it right between two lines of the stamp, and it is trusted then.
#[test]
fn a_time_from_before_a_synchronisation_never_gets_the_trust_from_after_it() {
    let (clock, trust) = (stamps().0, SimulatedTrust::untrusted());
    let boot = BootId::new("boot-1").unwrap();
    let stamps = Stamps::new(clock.clock(), trust.trust(), boot, None).unwrap();
    let right = clock.clock().now().civil();
    clock.set_civil(right + Duration::from_secs(20 * 60));
    let set = clock.clone();
    clock.after_reading(1, move || {
        set.set_civil(right);
        trust.set(SimulatedTrust::trusted().trust().now());
    });
    let [before, after] = [stamps.now(), stamps.now()];
    assert_eq!(before.at_utc_us() - after.at_utc_us(), 20 * 60 * 1_000_000);
    assert_eq!((before.clock_trusted, after.clock_trusted), (false, true));
}

/// Everybody who can act, everything that can come of it, a part of a record, and times on both sides of 1970.
#[test]
fn whoever_acted_and_whatever_came_of_it_comes_back_as_it_was_given() {
    let name = || Name::new("Ada").unwrap();
    let person = Who::Person {
        id: id(1),
        name: name(),
    };
    let alone = Who::Agent {
        id: id(2),
        name: name(),
        sponsor: None,
    };
    let application = Who::Application {
        id: id::<kind::Application>(3) as ApplicationId,
        name: name(),
    };
    let service = Who::Service {
        service: NodeService::Node,
        id: id(4),
    };
    let actors = [
        person,
        Who::PersonAsNamed(name()),
        alone,
        application,
        service,
        Who::AtTheDevice,
    ];
    let outcomes = [
        (Outcome::Applied, Outcome::Applied),
        (Outcome::Shadowed, Outcome::Shadowed),
        (Outcome::Refused("a"), Outcome::Refused("a".into())),
        (Outcome::Failed("b_2"), Outcome::Failed("b_2".into())),
        (Outcome::Unknown, Outcome::Unknown),
    ];
    let part = Subject::part(id::<kind::FaultCase>(6), 3, PartKind::FaultEpisode);
    let before_1970 = UNIX_EPOCH - Duration::from_micros(1_500_001);
    let (clock, _) = stamps();
    clock.set_civil(before_1970);
    let mut entries = Vec::new();
    let mut expected = Vec::new();
    for (place, who) in actors.into_iter().enumerate() {
        let (outcome, stored) = outcomes[place % outcomes.len()].clone();
        clock.advance(Duration::from_nanos(1000));
        let stamps = Stamps::new(
            clock.clock(),
            untrusted(),
            BootId::new("~").unwrap(),
            Some(3),
        )
        .unwrap();
        let mut act = act(&stamps, json!([place]));
        act.actor = who.clone().into();
        act.outcome = Some(outcome);
        act.subject = part.clone();
        entries.push(Entry::of(act).unwrap());
        let micros = Duration::from_micros(place as u64 + 1);
        let times = (before_1970 + micros, MonotonicTime::from_origin(micros));
        expected.push((who, stored, times));
    }
    let entries = follow(&reader(&stored(&entries)), after(0), 4).entries;
    let found = entries.into_iter().map(|entry| {
        assert_eq!(entry.subject, part);
        let times = (entry.civil, entry.monotonic);
        (entry.actor.who, entry.outcome.unwrap(), times)
    });
    assert_eq!(found.collect::<Vec<_>>(), expected);
}

/// The program that reads was killed as well. It has kept its cursor, and opens another reader.
#[test]
fn whoever_goes_on_from_a_kept_cursor_misses_nothing_across_kills_and_restarts() {
    let mut folder = stored(&[]);
    let mut cursor = reader(&folder).beginning().unwrap();
    assert_eq!(cursor, after(0));
    let mut heard = Vec::new();
    for round in 1..=5 {
        let (store, mut writer) = open(&folder);
        let start = writer.change(|change| journal_id(change, id(round)));
        assert_eq!(start, Ok(id(9)));
        let words = |step| format!("{round} {step}");
        store_both(&mut writer, &words("before the page")).unwrap();
        let kept = reader(&folder);
        let page = kept.page(cursor, at_most(9)).unwrap();
        assert_eq!(page.end, PageEnd::Newest);
        heard.extend(page.entries);
        cursor = page.cursor;
        store_both(&mut writer, &words("after it")).unwrap();
        // Killed while a third one was going on.
        let entry = entry("never stored");
        let mut left = None;
        let going_on = writer.change(|change| {
            append(change, &entry)?;
            left = Some(folder.as_after_a_kill());
            Err::<(), _>(NotAppended::NoNumberLeft)
        });
        assert!(going_on.is_err());
        drop((kept, store, writer));
        folder = left.unwrap();
    }
    heard.extend(reader(&folder).page(cursor, at_most(9)).unwrap().entries);
    let steps = (1..=5).flat_map(|round| ["before the page", "after it"].map(|it| (round, it)));
    let expected: Vec<_> = (1..)
        .zip(steps)
        .map(|(number, (round, step))| (number, format!(r#"{{"words":"{round} {step}"}}"#)))
        .collect();
    let heard: Vec<_> = heard
        .iter()
        .map(|entry| (entry.sequence, entry.body.to_string()))
        .collect();
    assert_eq!(heard, expected);
}

/// Neither waits for the other. The one that writes appends one to three entries in a change.
#[test]
fn whoever_reads_while_another_thread_writes_gets_no_gap_and_no_repeat() {
    const ALL: u64 = 400;
    let folder = stored(&[]);
    let (_store, mut writer) = open(&folder);
    let is_done = AtomicBool::new(false);
    let reader = reader(&folder);
    thread::scope(|threads| {
        let writing = threads.spawn(|| {
            let mut last = 0;
            while last < ALL {
                let entries = vec![bare(); usize::try_from(last % 3).unwrap() + 1];
                let append_all = |change: &Transaction<'_>| {
                    let mut entries = entries.iter();
                    entries.try_fold(0, |_, entry| append(change, entry))
                };
                last = writer.change(append_all).unwrap();
            }
            is_done.store(true, Ordering::Release);
            last
        });
        let (mut cursor, mut pages, mut last_newest) = (after(0), 0, 0);
        loop {
            let was_done = is_done.load(Ordering::Acquire) || writing.is_finished();
            let page = reader.page(cursor, at_most(7)).unwrap();
            let next = cursor.after + 1..=page.cursor.after;
            assert_eq!(numbers(&page.entries), next.collect::<Vec<_>>());
            assert!(page.newest >= page.cursor.after.max(last_newest));
            (cursor, last_newest) = (page.cursor, page.newest);
            pages += usize::from(!page.entries.is_empty());
            if was_done && page.end == PageEnd::Newest {
                break;
            }
        }
        assert_eq!(cursor.after, writing.join().unwrap());
        assert!(pages > 1);
    });
}

#[test]
fn a_page_has_as_many_entries_as_were_asked_for_and_never_more_than_the_longest() {
    const ALL: usize = Reader::LONGEST_PAGE + 1;
    let folder = stored(&vec![bare(); ALL]);
    let reader = reader(&folder);
    for (from, limit, last, end) in [
        (0, 1, 1, PageEnd::Limit),
        (0, ALL - 1, ALL - 1, PageEnd::Limit),
        (0, ALL, ALL - 1, PageEnd::Limit),
        (0, usize::MAX, ALL - 1, PageEnd::Limit),
        // The last one is on it, and the page is full.
        (1, ALL - 1, ALL, PageEnd::Newest),
        (ALL - 3, 2, ALL - 1, PageEnd::Limit),
        (ALL - 3, 3, ALL, PageEnd::Newest),
        (ALL, 1, ALL, PageEnd::Newest),
    ] {
        let page = reader.page(after(from as u64), at_most(limit)).unwrap();
        let expected = (from as u64 + 1..=last as u64).collect::<Vec<_>>();
        assert_eq!(numbers(&page.entries), expected, "{from} {limit}");
        assert_eq!(page.cursor, after(last as u64), "{from} {limit}");
        assert_eq!((page.end, page.newest), (end, ALL as u64), "{from} {limit}");
    }
}

/// It is counted in the bytes that the hashes cover, and one more entry would go past the most of them.
#[test]
fn a_page_of_the_greatest_entries_ends_at_its_size() {
    const MOST: usize = 1024 * 1024;
    let folder = stored(&vec![largest(); 25]);
    let raw = plain(&folder);
    let row = "SELECT * FROM base_journal WHERE sequence = 1";
    let size = raw.query_row(row, [], |row| {
        Ok(bytes::of(&covered(row), &others(&raw, 1)).len())
    });
    let each = MOST / size.unwrap();
    assert!((8..25).contains(&each), "{each} on a page");
    let page = reader(&folder).page(after(0), at_most(1000)).unwrap();
    assert_eq!((page.entries.len(), page.end), (each, PageEnd::Limit));
    let page = reader(&folder).page(page.cursor, at_most(1000)).unwrap();
    assert_eq!(page.entries[0].others.len(), MOST_OTHERS);
    assert_eq!(page.entries[0].body.len(), LONGEST_BODY);
    let all = follow(&reader(&folder), after(0), 1000);
    assert_eq!((all.entries.len(), all.damaged.len()), (25, 0));
}

/// The name of a person and the body can be anybody's text, and all of these go into the log.
#[test]
fn neither_an_entry_nor_an_error_shows_a_body_or_a_name() {
    let entry = altered(|act| {
        act.actor = Who::PersonAsNamed(Name::new("Grace").unwrap()).into();
        act.body = json!("a secret");
    });
    let folder = stored(&[entry.unwrap()]);
    let page = reader(&folder).page(after(0), at_most(1)).unwrap();
    let shown = format!("{page:?}");
    assert!(shown.contains("base.example.seen"), "{shown}");
    for hidden in ["Grace", "secret"] {
        assert!(!shown.contains(hidden), "{shown}");
    }
}

#[test]
fn each_refusal_says_why() {
    let (journal, found): (JournalId, JournalId) = (id(1), id(2));
    let go_on = Cursor { journal, after: 7 };
    let broken = Broken {
        sequence: 4,
        how: Damage::Missing,
    };
    for (why, says) in [
        (
            NoPage::Store(StoreError::Gone),
            StoreError::Gone.to_string(),
        ),
        (
            NoPage::NoId,
            "the node journal has no id yet, and gets one when the node starts".to_owned(),
        ),
        (
            NoPage::OtherJournal { journal, found },
            format!("the cursor is of the node journal {journal}, and this one is {found}"),
        ),
        (
            NoPage::Ahead {
                after: 9,
                newest: 5,
            },
            "the cursor is after the entry 9, and the newest of the node journal is 5".to_owned(),
        ),
        (
            NoPage::Damaged { broken, go_on },
            "the entry 4 of the node journal is missing. Go on from 8".to_owned(),
        ),
    ] {
        assert_eq!(why.to_string(), says);
    }
}
