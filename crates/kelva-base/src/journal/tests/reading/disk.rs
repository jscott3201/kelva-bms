//! That an error of the disk holds back only what is on the page of the file that has it.

use std::fs::OpenOptions;
use std::sync::{Arc, Mutex};

use super::*;

/// A journal with an error of the disk for one page of its table, open for a reader and for a writer.
struct WithABadPage {
    reader: Reader,
    writer: Writer,
    /// The numbers of the entries on that page.
    on_it: Vec<u64>,
    _files: (Store, Folder),
}

impl WithABadPage {
    /// A hundred entries, to which somebody `does` something first. The log has only the page with the entry `number`,
    /// and is cut short under a reader that is open. So the disk has an error for that page and for no other, and SQLite
    /// does not say that the file is damaged. The writer has the page in its memory.
    fn at(number: i64, does: &str) -> Self {
        let folder = a_hundred();
        // Nothing is left on a page then of the rows that it had once.
        drop(tamper(&folder, &format!("{does}; VACUUM")));
        Self::of(folder, number)
    }

    fn of(folder: Folder, number: i64) -> Self {
        let on_it = page_with(&folder, number).1;
        let on_it = on_it.into_iter().map(i64::unsigned_abs).collect();
        let (store, mut writer) = open(&folder);
        let write = "UPDATE base_journal SET at_utc_us = at_utc_us + 1 WHERE sequence =";
        does_with(&mut writer, &format!("{write} {number}"));
        let reader = reader(&folder);
        let log = OpenOptions::new().write(true).open(folder.log()).unwrap();
        log.set_len(log.metadata().unwrap().len() - 1).unwrap();
        Self {
            reader,
            writer,
            on_it,
            _files: (store, folder),
        }
    }

    fn page(&self, after_it: u64) -> Result<Page, NoPage> {
        self.reader.page(after(after_it), at_most(1000))
    }
}

fn does_with(writer: &mut Writer, does: &str) {
    let done = writer.change(|change| Ok::<_, StoreError>(change.execute_batch(does)?));
    done.unwrap();
}

#[test]
fn the_entries_before_one_that_the_disk_does_not_give_are_given_whatever_the_limit_is() {
    let WithABadPage { reader, on_it, .. } = &WithABadPage::at(50, "");
    let before = on_it[0] - 1;
    for limit in [1000, 60, 30, 1] {
        let mut given = Vec::new();
        let mut cursor = after(0);
        let error = loop {
            match reader.page(cursor, at_most(limit)) {
                Ok(page) => {
                    assert_ne!(page.end, PageEnd::Newest);
                    let is_cut = page.cursor.after == before && page.entries.len() < limit;
                    assert_eq!(page.end == PageEnd::Damage, is_cut, "{limit}");
                    given.extend(numbers(&page.entries));
                    cursor = page.cursor;
                }
                Err(error) => break error,
            }
        };
        assert_eq!(given, (1..=before).collect::<Vec<_>>(), "{limit}");
        // It is not passed over, and the cursor is good for the next try.
        assert!(is_of_the_disk(&error), "{error:?}");
        assert_eq!(reader.page(cursor, at_most(limit)), Err(error));
    }
}

/// By which the newest entry is found. Without it nobody would know where to stop.
#[test]
fn an_error_of_the_disk_at_the_end_of_the_journal_holds_back_no_entry_before_it() {
    let last_page = page_with(&a_hundred(), 100).1;
    // The last page has one entry then, which cannot show that it is the newest.
    let but_one = format!("DELETE FROM base_journal WHERE sequence > {}", last_page[0]);
    for (bad, does, newest) in [(100, "", 100), (last_page[0] - 1, &*but_one, last_page[0])] {
        let journal = WithABadPage::at(bad, does);
        let (before, newest) = (journal.on_it[0] - 1, newest.unsigned_abs());
        let page = journal.page(0).unwrap();
        assert_eq!(numbers(&page.entries), (1..=before).collect::<Vec<_>>());
        assert_eq!((page.newest, page.end), (newest, PageEnd::Damage));
        let error = journal.page(before).unwrap_err();
        assert!(is_of_the_disk(&error), "{error:?}");
        let ahead = journal.page(newest + 1).unwrap_err();
        assert!(matches!(ahead, NoPage::Ahead { newest: it, .. } if it == newest));
    }
}

/// Only the start before the page is not known. So its first entry is marked, and nobody misses a start.
#[test]
fn an_error_of_the_disk_before_the_cursor_holds_nothing_back() {
    let journal = WithABadPage::at(50, "");
    let last = *journal.on_it.last().unwrap();
    let page = journal.page(last).unwrap();
    let expected: Vec<u64> = (last + 1..=100).collect();
    assert_eq!(numbers(&page.entries), expected);
    let marked = page.entries.iter().filter(|entry| entry.is_first_of_start);
    let marked: Vec<u64> = marked.map(|entry| entry.sequence).collect();
    assert_eq!((marked, page.end), (vec![last + 1], PageEnd::Newest));
}

/// The way back from the entry after the hole leads to the bad page.
#[test]
fn an_error_of_the_disk_before_a_hole_does_not_hold_back_what_is_behind_the_hole() {
    for (bad, wide) in [(50, 9), (10, 75)] {
        let last = *page_with(&a_hundred(), bad).1.last().unwrap();
        let hole = format!("sequence > {last} AND sequence <= {last} + {wide}");
        let journal = WithABadPage::at(bad, &format!("DELETE FROM base_journal WHERE {hole}"));
        let last = last.unsigned_abs();
        let found = follow(&journal.reader, after(last), 1000);
        let expected: Vec<u64> = (last + wide + 1..=100).collect();
        assert_eq!(numbers(&found.entries), expected, "{wide}");
        // Beyond the numbers that are looked for one by one it is not known that there is none, and it goes on in steps.
        let steps = if wide > 64 { 2 } else { 1 };
        assert_eq!(found.damaged.len(), steps, "{wide}: {:?}", found.damaged);
        let next = found.damaged.last().unwrap().2;
        assert_eq!(next, last + wide + 1);
    }
}

/// A page near the end of the table, and the whole index by the kinds. The last rows say which entry is the newest.
#[test]
fn a_bad_page_near_the_end_and_a_bad_index_hold_back_only_what_is_on_the_page() {
    let folder = a_hundred();
    let root =
        "SELECT CAST(rootpage AS TEXT) FROM sqlite_schema WHERE name = 'base_journal_by_kind'";
    let root: usize = ask(&folder, root)[0].parse().unwrap();
    damage_page(&folder, root - 1);
    let (page, on_it) = page_with(&folder, 75);
    let without_the_page = folder.as_after_a_kill();
    damage_page(&without_the_page, page);
    let bad = WithABadPage::of(folder, 75);
    for reader in [&reader(&without_the_page), &bad.reader] {
        let page = reader.page(after(0), at_most(1000)).unwrap();
        assert_eq!(page.cursor.after, on_it[0].unsigned_abs() - 1);
        assert_eq!((page.newest, page.end), (100, PageEnd::Damage));
        let page = reader.page(after(100), at_most(1000)).unwrap();
        assert_eq!((page.newest, page.end), (100, PageEnd::Newest));
    }
}

/// SQLite ends the transaction of a page at an error of the disk, and answers on without one. Here another journal takes
/// the place of this one at some of the steps of a page.
#[test]
fn nothing_of_another_journal_is_given_after_an_error_of_the_disk() {
    let theirs = stored(&[entry("theirs")]);
    let hash = &ask(&theirs, "SELECT hex(hash) FROM base_journal")[0];
    let says = "UPDATE base_journal SET body = '{\"words\":\"theirs\"}'";
    let new = id::<kind::Journal>(8);
    for (from, theirs) in [
        // An entry of it that can be read.
        (0, format!("{says}, hash = x'{hash}' WHERE sequence = 1")),
        // The cursor is ahead of its newest entry.
        (84, "DELETE FROM base_journal WHERE sequence > 9".to_owned()),
        // An entry that is damaged there.
        (0, format!("{says} WHERE sequence = 1")),
    ] {
        let swap = format!("UPDATE base_journal_identity SET id = '{new}'; {theirs}");
        let (mut ours, mut refused) = (0, 0);
        for step in (1..).step_by(20) {
            let WithABadPage {
                mut reader,
                mut writer,
                _files,
                ..
            } = WithABadPage::at(100, "");
            let without = reader.page(after(from), at_most(3));
            let taken = Arc::new(Mutex::new(0));
            let (count, swap) = (Arc::clone(&taken), swap.clone());
            let swap_then = move || {
                let mut count = count.lock().unwrap();
                *count += 1;
                if *count == step {
                    does_with(&mut writer, &swap);
                }
                false
            };
            let connection = reader.connection();
            connection.progress_handler(1, Some(swap_then)).unwrap();
            let (journal, found) = (id(9), new);
            let another = NoPage::OtherJournal { journal, found };
            match reader.page(after(from), at_most(3)) {
                Err(error) if error == another => refused += 1,
                page => {
                    assert_eq!(page, without, "swapped at the step {step}: {theirs}");
                    ours += 1;
                }
            }
            if *taken.lock().unwrap() < step {
                break;
            }
        }
        assert!(ours > 0 && refused > 0, "{ours}, {refused}: {theirs}");
    }
}

fn is_of_the_disk(error: &NoPage) -> bool {
    matches!(error, NoPage::Store(StoreError::Sqlite(words)) if words.contains("disk I/O error"))
}
