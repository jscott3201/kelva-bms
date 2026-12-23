//! What the journal has of a part when the store refused an entry of it.

use std::fs;
use std::path::PathBuf;

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use rusqlite::Connection;
use tokio::time::sleep;

use super::keeps_changing::Kept;
use super::*;
use crate::node::entries::tests::entries;

const MISSED: &str = "the journal misses a change of a part";
const AGAIN: &str = "the journal has the state of a part again";

/// Another program that can lock the store. The journal does not wait long for it.
fn locker(kept: &mut Kept) -> Connection {
    kept.by_hand.writer().wait_at_most(SECOND / 500);
    Connection::open(kept.folder.store()).unwrap()
}

fn set_locked(by: &Connection, is_locked: bool) {
    if is_locked == by.is_autocommit() {
        let does = ["ROLLBACK", "BEGIN IMMEDIATE"][usize::from(is_locked)];
        by.execute_batch(does).unwrap();
    }
}

/// The body of each entry of a part.
fn stored(folder: &Folder) -> Vec<Json> {
    let entries = entries(folder).into_iter();
    let changes = entries.filter(|(kind, ..)| kind == "node.part.changed");
    changes.map(|(.., body)| body).collect()
}

fn body(part: &str, change: [&str; 3], held_back: u64, not_stored_before: u64) -> Json {
    let [before, after, cause] = change;
    json!({
        "part": part,
        "before": before,
        "after": after,
        "cause": cause,
        "held_back": held_back,
        "not_stored_before": not_stored_before,
    })
}

/// The issue has this scene in these words. The part is a task, and the kit makes it stall. It marks each half second, so
/// it is stalled ten seconds or eleven after a fault.
#[tokio::test(start_paused = true)]
async fn a_part_that_stalls_for_good_while_the_store_is_locked_is_told_as_stalled_a_minute_after_a_refused_entry()
 {
    let mut kept = Kept::new();
    let locker = locker(&mut kept);
    let heartbeat = kept.watched.watch(Part::Collection, specs::COLLECTION);
    tokio::spawn(async move {
        loop {
            heartbeat.while_idle(sleep(SECOND / 2)).await;
        }
    });
    let mut second = 0;
    let mut run = async |kept: &mut Kept, until: u32| {
        while second < until {
            second += 1;
            sleep(SECOND).await;
            kept.driver.mark();
            kept.api.mark();
            kept.watched.look_after(SECOND);
            while kept.by_hand.store_next().is_some() {}
        }
        kept.watched.state(Part::Collection)
    };
    let stall = |kept: &Kept| kept.watched.children.put_in(Part::Collection, Fault::Stall);

    let first = stall(&kept);
    assert_eq!(run(&mut kept, 12).await, ChildState::Stalled);
    drop(first);
    assert_eq!(run(&mut kept, 14).await, ChildState::Running);
    let _for_good = stall(&kept);
    assert_eq!(run(&mut kept, 26).await, ChildState::Stalled);
    assert_eq!(stored(&kept.folder).len(), 1);

    // The minute is over in here, and then two more.
    set_locked(&locker, true);
    run(&mut kept, 200).await;
    assert_eq!(stored(&kept.folder).len(), 1);
    assert_eq!(kept.log.with(MISSED).len(), 1);
    assert_eq!(kept.log.with(AGAIN), Vec::<String>::new());
    set_locked(&locker, false);
    run(&mut kept, 260).await;
    let told = stored(&kept.folder);
    // It went on, and then it hung again.
    let expected = body("collection", ["stalled", "stalled", "silent"], 2, 3);
    assert_eq!((told.len(), &told[1]), (2, &expected));
    run(&mut kept, 1000).await;
    assert_eq!(stored(&kept.folder).len(), 2);
    assert_eq!(kept.log.with(MISSED).len(), 1);
    let again = format!("INFO {AGAIN} part=collection after=stalled held_back=2 refused=3");
    assert_eq!(kept.log.with(AGAIN), [again]);
    assert_eq!(kept.close(), Vec::<String>::new());
}

/// Nothing changes meanwhile, and the entry that is stored at last is the first one of the driver.
#[test]
fn an_entry_is_tried_again_each_minute_until_a_store_that_was_full_or_gone_takes_it() {
    fn away(kept: &Kept) -> (PathBuf, PathBuf) {
        let here = kept.folder.store();
        (here.with_file_name("away"), here)
    }
    type Does = fn(&mut Kept);
    let full: [Does; 2] = [
        |kept| kept.by_hand.leave_room(0),
        |kept| kept.by_hand.leave_room(100),
    ];
    let gone: [Does; 2] = [
        |kept| fs::rename(away(kept).1, away(kept).0).unwrap(),
        |kept| fs::rename(away(kept).0, away(kept).1).unwrap(),
    ];
    for [breaks, mends] in [full, gone] {
        let mut kept = Kept::new();
        breaks(&mut kept);
        kept.run(129, |_| false, 0..0);
        assert_eq!(kept.log.with(&format!("{MISSED} part=driver")).len(), 1);
        mends(&mut kept);
        kept.run(400, |_| false, 0..0);
        let again = format!("INFO {AGAIN} part=driver after=stalled held_back=1 refused=2");
        assert_eq!(kept.log.with(AGAIN), [again]);
        let told = stored(&kept.folder).into_iter();
        let told: Vec<_> = told.filter(|body| body["part"] == "driver").collect();
        // The one that filled the disk was refused as well.
        let missing = told[0]["not_stored_before"].as_u64().unwrap();
        assert!((2..=3).contains(&missing), "{missing}");
        let change = ["running", "stalled", "silent"];
        assert_eq!(told, [body("driver", change, 1, missing)]);
        assert_eq!(kept.close(), Vec::<String>::new());
    }
}

/// The entry of the end does not wait to hear of the one before it. Both are refused after all, and a minute later there
/// is another one: a stop can take three.
#[test]
fn the_entry_after_a_refused_end_has_what_each_refused_one_was_to_tell() {
    let mut kept = Kept::new();
    let locker = locker(&mut kept);
    for _ in 0..10 {
        kept.api.mark();
        kept.watched.look_after(SECOND);
    }
    let now = kept.watched.clock.clock().now().monotonic();
    kept.watched.children.ended(Part::Driver, now);
    set_locked(&locker, true);
    for _ in 0..2 {
        assert!(matches!(kept.by_hand.store_next(), Some((_, _, false))));
    }
    set_locked(&locker, false);
    kept.run(100, |_| true, 0..0);
    let change = ["running", "stopping", "ended_unasked"];
    assert_eq!(stored(&kept.folder), [body("driver", change, 2, 2)]);
    assert_eq!(kept.close(), Vec::<String>::new());
}

/// How many seconds pass until a look at the two parts, which of them have marked before it, which one ends a second
/// after it, how many entries the store gets to then, and whether it is free for them.
type Step = (u32, [bool; 2], Option<Part>, usize, bool);

fn step() -> impl Strategy<Value = Step> {
    let seconds = prop_oneof![Just(1_u32), Just(20), Just(60)];
    let ends = prop_oneof![30 => Just(None), 1 => select(&PARTS).prop_map(Some)];
    (seconds, any::<[bool; 2]>(), ends, 0..3_usize, any::<bool>())
}

const PARTS: [Part; 2] = [Part::Driver, Part::Api];

/// What the two parts did and what became of their entries, by the clock of the looks in microseconds.
#[derive(Default)]
struct Did {
    changes: Vec<(Part, i64, ChildState, ChildState)>,
    /// When each entry was made, and whether it is stored.
    tries: Vec<(Part, i64, bool)>,
}

impl Did {
    /// Does something to the parts, and notes what that changes.
    fn note(&mut self, kept: &mut Kept, does: impl FnOnce(&mut Kept)) {
        let states = |kept: &Kept| PARTS.map(|part| kept.watched.state(part));
        let before = states(kept);
        does(kept);
        let now = kept.watched.clock.clock().now().monotonic();
        let now = i64::try_from(now.since_origin().as_micros()).unwrap();
        for ((part, before), after) in PARTS.into_iter().zip(before).zip(states(kept)) {
            if before != after {
                self.changes.push((part, now, before, after));
            }
        }
    }

    fn take(&mut self, step: Step, kept: &mut Kept, locker: &Connection) {
        let (seconds, marks, ends, entries, is_free) = step;
        self.note(kept, |kept| {
            let heartbeats = [&kept.driver, &kept.api].into_iter().zip(marks);
            heartbeats
                .filter(|(_, marks)| *marks)
                .for_each(|(it, _)| it.mark());
            kept.watched.look_after(seconds * SECOND);
        });
        if let Some(part) = ends {
            self.note(kept, |kept| {
                kept.watched.clock.advance(SECOND);
                let now = kept.watched.clock.clock().now().monotonic();
                // The second time it changes nothing.
                kept.watched.children.ended(part, now);
            });
        }
        set_locked(locker, !is_free);
        let tries = (0..entries).map_while(|_| kept.by_hand.store_next());
        self.tries.extend(tries);
    }

    /// Checks what the journal and the log have of a part against what it did. `stored` is the journal of both.
    fn check(&self, part: Part, stored: &[Json], log: &Log) {
        let tries = self.tries.iter().filter(|(of, ..)| *of == part);
        let tries: Vec<_> = tries.map(|(_, at, is_stored)| (*at, *is_stored)).collect();
        let changes = self.changes.iter().filter(|(of, ..)| *of == part);
        let ends = changes
            .clone()
            .filter(|(.., after)| *after == ChildState::Stopping);
        let ends: Vec<_> = ends.map(|(_, at, ..)| *at).collect();
        for pair in tries.windows(2) {
            let is_a_minute = pair[1].0 - pair[0].0 >= 60_000_000;
            assert!(is_a_minute || ends.contains(&pair[1].0), "{tries:?}");
        }
        let mut changes = changes.peekable();
        let mut stored = stored.iter().filter(|body| body["part"] == part.code());
        let mut state = ChildState::Running;
        let (mut refused, mut missed, mut again) = (0, 0, Vec::new());
        for (at, is_stored) in tries {
            if !is_stored {
                missed += usize::from(refused == 0);
                refused += 1;
                continue;
            }
            // Every change that no entry has had, up to the moment of this one.
            let told = std::iter::from_fn(|| changes.next_if(|(_, when, ..)| *when <= at));
            let told: Vec<_> = told.collect();
            let (_, when, _, after) = told.last().expect("there is nothing to tell");
            let held_back = told.len() - usize::from(*when == at);
            let body = stored.next().unwrap();
            assert_eq!(body["before"], state.code(), "{body}");
            assert_eq!(body["after"], after.code(), "{body}");
            assert_eq!(body["held_back"], held_back, "{body}");
            if refused > 0 {
                let words = format!("after={after} held_back={held_back} refused={refused}");
                again.push(format!("INFO {AGAIN} part={part} {words}"));
            }
            (state, refused) = (*after, 0);
        }
        assert_eq!(stored.next(), None);
        assert_eq!(log.with(&format!("{MISSED} part={part}")).len(), missed);
        assert_eq!(log.with(&format!("{AGAIN} part={part}")), again);
        let left = changes.count();
        let line = format!("have no entry in the journal part={part} count=");
        let told = log.with(&line);
        assert_eq!(told.len(), usize::from(left > 0));
        assert!(
            told.iter().all(|told| told.ends_with(&format!("={left}"))),
            "{told:?}"
        );
    }
}

proptest! {
    /// Some of the stories end with a store that is free, and nothing is left to tell then.
    #[test]
    fn each_change_of_a_part_is_counted_once_whatever_the_store_refuses(
        steps in vec(step(), 1..40),
        ends_well in any::<bool>(),
    ) {
        let (mut kept, mut did) = (Kept::new(), Did::default());
        for child in &mut kept.watched.children.list {
            child.spec.stall_limit = SECOND;
        }
        let locker = locker(&mut kept);
        let calm: Step = (60, [false; 2], None, 10, true);
        for step in steps.into_iter().chain(vec![calm; if ends_well { 3 } else { 0 }]) {
            did.take(step, &mut kept, &locker);
        }
        set_locked(&locker, false);
        let told = kept.close();
        prop_assert!(!ends_well || told.is_empty(), "{:?}", told);
        let stored = stored(&kept.folder);
        let mut missing = did.tries.split(|(.., is_stored)| *is_stored).map(<[_]>::len);
        for body in &stored {
            prop_assert_eq!(&body["not_stored_before"], &json!(missing.next().unwrap()));
        }
        for part in PARTS {
            did.check(part, &stored, &kept.log);
        }
    }
}
