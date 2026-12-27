//! A store that is busy or full, or does not say whether a call is stored, and a power failure while one is written.

use std::{fs, thread};

use super::*;
use crate::publish::tests::stored::nobody_knows;

const FULL: StoreError = StoreError::Full;

/// A site with a draft that has two of its changes and waits for its last one.
fn before_the_last_call() -> (Site, Filler) {
    let mut site = Site::new();
    let filler = site.opens_to_fill(1, 3).unwrap();
    let filler = partly(site.fills(filler, 1..3));
    (site, filler)
}

/// SQLite fails at the end, and nothing of the opening or of the call is stored.
#[test]
fn a_call_of_which_nobody_knows_leaves_no_open_draft() {
    let mut site = Site::new();
    let before = site.everything();
    let [fails, goes] = nobody_knows("model_draft");
    by_hand(&site.folder, &fails);
    let refused = not_filled(site.opens_to_fill(1, 3));
    assert!(matches!(refused.why, ChangeError::NotKnown(_)));
    assert_eq!(refused.left, None);
    by_hand(&site.folder, &goes);
    assert_eq!(site.everything(), before);

    for last in [2..3, 2..4] {
        let filler = site.opens_to_fill(last.end, 3).unwrap();
        let filler = partly(site.fills(filler, 1..2));
        let [fails, goes] = nobody_knows("model_draft_change");
        by_hand(&site.folder, &fails);
        let number = last.end;
        let refused = not_filled(site.fills(filler, last));
        assert!(matches!(refused.why, ChangeError::NotKnown(_)));
        assert_eq!(refused.left, None);
        by_hand(&site.folder, &goes);
        assert_eq!(site.filled(number), (1, State::Discarded, Some(marked(3))));
    }
}

/// It was stored although nobody knew. The last call has made the draft whole, and before the filler has its turn to look
/// at that, somebody else has edited the draft, published it or discarded it. All of that stays.
#[test]
fn a_last_call_that_was_stored_after_all_is_not_undone() {
    let does: [fn(&mut Site, DraftRef); 5] = [
        |_, _| (),
        |site, at| {
            site.take_back(at, 1);
        },
        |site, at| {
            let blower = named("Blower");
            site.add(at, &[point("pt_1", Some(&blower))]);
        },
        |site, at| {
            let done = site.writer.change(|change| publish_as(change, at));
            done.unwrap();
        },
        |site, at| {
            site.discard(at);
        },
    ];
    for (case, does) in does.into_iter().enumerate() {
        let (mut site, filler) = before_the_last_call();
        let (at, is_whole) = site.fills_in_parts(&filler, 3..4, |_| ()).unwrap();
        assert!(is_whole);
        does(&mut site, at);
        let (by, before) = (site.by(), site.everything());
        let after = filler.after(&mut site.writer, ChangeError::NotKnown(FULL), &by);
        assert_eq!(after, Ok(at), "{case}");
        assert_eq!(site.everything(), before, "{case}");
    }
}

/// An opening or a call that was not the last one, also when somebody has taken the mark away in the file.
#[test]
fn a_part_is_not_taken_for_a_last_call_that_was_stored_after_all() {
    for (here, has_mark) in [(0, true), (2, true), (2, false)] {
        let mut site = Site::new();
        let mut filler = site.opens_to_fill(1, 3).unwrap();
        if here > 0 {
            filler = partly(site.fills(filler, 1..3));
        }
        if !has_mark {
            site.unmark();
        }
        let by = site.by();
        let refused = filler.after(&mut site.writer, ChangeError::NotKnown(FULL), &by);
        assert_eq!(refused.unwrap_err().left, None);
        let mark = has_mark.then_some(marked(3));
        assert_eq!(site.filled(1), (here, State::Discarded, mark));
    }
}

/// The file is away just when the change is over, so nobody knows, and it is not back when the filler looks.
#[test]
fn an_opening_that_was_stored_while_nobody_knows_names_the_draft() {
    let mut site = Site::new();
    let (here, by) = (&site.folder.file(), &site.by());
    let away = &here.with_extension("away");
    let store = Store::open(here).unwrap();
    let mut writer = store.writer(&tables()).unwrap();
    let locker = Connection::open(here).unwrap();
    locker.execute_batch("BEGIN IMMEDIATE").unwrap();
    let opened = thread::scope(|scope| {
        let opens =
            scope.spawn(|| Filler::open(&mut writer, id(1), "Roll back", marked(3), Some(1), by));
        // It has seen that the file is there before it waits for the lock.
        while store.holder().is_none_or(|holder| holder.by.is_some()) {
            assert!(!opens.is_finished(), "it did not wait for the lock");
            thread::yield_now();
        }
        fs::rename(here, away).unwrap();
        locker.execute_batch("COMMIT").unwrap();
        opens.join().unwrap()
    });
    fs::rename(away, here).unwrap();
    let NotFilled { why, left } = not_filled(opened);
    assert!(matches!(why, ChangeError::NotKnown(_)), "{why:?}");
    assert_eq!(left, Some(id(1)));
    assert_eq!(site.filled(1), (0, OPEN, Some(marked(3))));
}

/// Somebody alters the file after the last call has looked at it and before it has its turn to write: the number that the
/// mark says, or how many changes there are. Nothing of the call is stored then, and the draft keeps its mark.
#[test]
fn a_last_call_that_does_not_find_every_change_makes_no_draft_whole() {
    for sql in [
        "UPDATE model_draft SET filling_changes = 2",
        "UPDATE model_draft SET filling_changes = 4",
        "DELETE FROM model_draft_change WHERE ordinal = 1",
    ] {
        let (mut site, filler) = before_the_last_call();
        let stored = site.fills_in_parts(&filler, 3..4, |folder| by_hand(folder, sql));
        let altered = DraftRefused::Altered("filling_changes");
        assert_eq!(stored, Err(ChangeError::NotStored(altered)), "{sql}");
        let draft = site.read(id(1)).unwrap();
        assert_eq!((draft.state, draft.at.revision), (OPEN, 2), "{sql}");
        assert!(draft.filling.is_some(), "{sql}");
    }
}

/// The journal takes nothing, so the discard is not stored either: not after a call that is refused, and not by whoever
/// gives the draft up.
#[test]
fn a_draft_that_cannot_be_discarded_is_named_and_keeps_its_mark() {
    for gives_up in [false, true] {
        let (mut site, filler) = before_the_last_call();
        by_hand(
            &site.folder,
            "CREATE TRIGGER refuses AFTER INSERT ON base_journal BEGIN SELECT RAISE(ABORT, 'no'); END",
        );
        if gives_up {
            let by = site.by();
            let given_up = filler.give_up(&mut site.writer, &by);
            assert!(matches!(given_up, Err(ChangeError::NotStored(_))));
        } else {
            let refused = not_filled(site.fills(filler, 3..6));
            let (would_be, said) = (5, 3);
            let more = DraftRefused::MoreThanSaid { would_be, said };
            assert_eq!(refused.why, ChangeError::NotStored(more));
            assert_eq!(refused.left, Some(id(1)));
        }
        assert_eq!(site.filled(1), (2, OPEN, Some(marked(3))));
        // A person does it later.
        by_hand(&site.folder, "DROP TRIGGER refuses");
        let at = site.read(id(1)).unwrap().at;
        site.discard(at);
    }
}

/// Nobody can discard it before it is mended, so a person has to hear of it.
#[test]
fn a_draft_that_cannot_be_read_any_more_is_named() {
    let (mut site, filler) = before_the_last_call();
    let two_lines = "UPDATE model_draft SET title = 'a' || char(10) || 'b'";
    by_hand(&site.folder, two_lines);
    let refused = not_filled(site.fills(filler, 3..4));
    let why = ChangeError::NotStored(DraftRefused::Altered("title"));
    let left = Some(id(1));
    assert_eq!(refused, NotFilled { why, left });
}

/// Another process has the lock for longer than the filler waits: at the opening, and at each call.
#[test]
fn a_store_that_stays_busy_leaves_a_draft_that_is_named() {
    let busy = ChangeError::NotStored(DraftRefused::Store(StoreError::Busy));
    for calls in 0..3 {
        let mut site = Site::new();
        site.writer.wait_at_most(Duration::from_millis(20));
        let mut filler = (calls > 0).then(|| site.opens_to_fill(1, 3).unwrap());
        if calls == 2 {
            filler = filler.map(|it| partly(site.fills(it, 1..3)));
        }
        let before = site.everything();
        let holds = Connection::open(site.folder.file()).unwrap();
        holds.execute_batch("BEGIN IMMEDIATE").unwrap();
        let refused = match filler {
            Some(filler) => not_filled(site.fills(filler, 3..4)),
            None => not_filled(site.opens_to_fill(1, 3)),
        };
        let left = (calls > 0).then(|| id(1));
        let why = busy.clone();
        assert_eq!(refused, NotFilled { why, left });
        holds.execute_batch("COMMIT").unwrap();
        assert_eq!(site.everything(), before);
    }
}

/// The disk has room for so many more pages, from the opening or from a call on. Every draft is whole without its mark, or
/// has it and is discarded or named.
#[test]
fn a_disk_that_fills_up_leaves_no_part_without_its_mark() {
    let mut ends = [0; 4];
    // Long names, so that a call takes some pages.
    let rows = |points: Range<u8>| {
        let rows = points.map(|number| (pt(number), named(&"n".repeat(250))));
        rows.collect::<Vec<_>>()
    };
    // How many other drafts there are, so that the last page of a table has less room or none, and the room on the disk.
    let sites = [(0, 6), (0, 12), (0, 24)];
    let sites = (0..32).map(|others| (others, 0)).chain(sites);
    let cases = sites.flat_map(|site| (0..3).map(move |calls| (calls, site)));
    for (calls, (others, room)) in cases {
        let mut site = Site::new();
        for other in 0..others {
            site.open(100 + other);
        }
        let mut result = Ok(None);
        for step in 0..3_u8 {
            if step == calls {
                let limit = site.writer.change(|change| {
                    let pages =
                        change.pragma_query_value(None, "page_count", |row| row.get::<_, i64>(0));
                    let most = pages.map_err(StoreError::from)? + room;
                    let set =
                        change.pragma_update_and_check(None, "max_page_count", most, |_| Ok(()));
                    set.map_err(StoreError::from)
                });
                limit.unwrap();
            }
            result = match result {
                Ok(None) if step == 0 => site.opens_to_fill(1, 120).map(Filled::Partly).map(Some),
                Ok(Some(Filled::Partly(filler))) => {
                    let rows = rows(60 * (step - 1)..60 * step);
                    let filled = site.fills_with(filler, &changes_of_points(&rows));
                    filled.map(Some)
                }
                other => other,
            };
        }
        let end = match result {
            Ok(filled) => {
                assert!(matches!(filled, Some(Filled::Whole(_))), "{filled:?}");
                assert_eq!(site.filled(1), (120, OPEN, None));
                0
            }
            Err(NotFilled { why, left }) => {
                let is_full = matches!(
                    why,
                    ChangeError::NotKnown(FULL)
                        | ChangeError::NotStored(DraftRefused::Store(FULL))
                        | ChangeError::NotStored(DraftRefused::Journal(
                            journal::NotAppended::Store(FULL)
                        ))
                );
                assert!(is_full, "{why:?}");
                if site.read(id(1)).is_err() {
                    assert_eq!((left, site.entries().len()), (None, usize::from(others)));
                    1
                } else {
                    let (here, state, mark) = site.filled(1);
                    assert!(here < 120 && mark == Some(marked(120)));
                    let is_left = left.is_some();
                    let expected = if is_left { OPEN } else { State::Discarded };
                    assert_eq!(state, expected);
                    2 + usize::from(is_left)
                }
            }
        };
        ends[end] += 1;
    }
    // So that this does not go quiet when a page holds more one day.
    assert!(ends.iter().all(|count| *count > 0), "{ends:?}");
}

/// The power fails after any number of the pages of the last call.
#[test]
fn a_draft_has_all_of_its_changes_on_the_disk_exactly_when_it_has_no_mark() {
    let (mut site, filler) = before_the_last_call();
    let start = site.folder.length_of_log();
    whole(site.fills(filler, 3..4));
    let end = site.folder.length_of_log();
    // The bytes of a page in the log, with what stands before it.
    let frame = 4096 + 24;
    let pages = (end - start) / frame;
    let mut states = Vec::new();
    for written in 0..=pages {
        let folder = site.folder.as_after_a_kill(start + written * frame);
        let (here, state, mark) = site.on(folder).filled(1);
        assert_eq!(state, OPEN);
        states.push((here, mark));
    }
    states.dedup();
    assert_eq!(states, [(2, Some(marked(3))), (3, None)]);
}
