//! The store of a node that has stopped, read as somebody does who does not take the word of the node for it: by a program
//! beside it, with SQLite's own check, the check of the chain and an export.
//!
//! What this cannot show by itself is that the newest entries were cut off: a shorter journal is a whole one. So whoever
//! calls it knows the last entry from somewhere else.

use std::num::NonZeroUsize;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::journal::{
    ChainPlace, Filter, Format, PageEnd, Reader, SHAPE, SUBJECT_SHAPE, Stopped, StoredEntry,
    check_chain, export,
};
use kelva_base::store::open_to_read;
use rusqlite::Connection;
use serde_json::Value as Json;

/// Every entry that the journal has so far, in the order of their numbers. The node may run.
pub fn entries(store: &Path) -> Vec<StoredEntry> {
    let reader = Reader::open(store, "checker").unwrap();
    let limit = NonZeroUsize::new(Reader::LONGEST_PAGE).unwrap();
    let mut entries = Vec::new();
    let mut cursor = reader.beginning().unwrap();
    loop {
        let page = reader.page(cursor, limit).unwrap();
        entries.extend(page.entries);
        cursor = page.cursor;
        match page.end {
            PageEnd::Newest => return entries,
            PageEnd::Limit => {}
            PageEnd::Damage => panic!(
                "after {} entries: {:?}",
                entries.len(),
                reader.page(cursor, limit)
            ),
        }
    }
}

/// The body of an entry.
pub fn body(entry: &StoredEntry) -> Json {
    serde_json::from_str(&entry.body).unwrap()
}

/// Checks the store of a node that has stopped, and gives every entry of its journal.
///
/// The three ways to read the journal say the same: its numbers go from 1 on without a gap, the chain holds from the first
/// entry to the last, and the export has the same entries with the same bodies, each with the hash of the one before it.
pub fn check(store: &Path) -> Vec<StoredEntry> {
    // To read alone is not enough for the check: SQLite passes over some of it on a connection that cannot write.
    let connection = Connection::open(store).unwrap();
    connection.execute_batch("PRAGMA query_only = 1").unwrap();
    let refused = connection.execute_batch("CREATE TABLE anything (one)");
    assert!(refused.is_err(), "this connection could write");
    let mut check = connection.prepare("PRAGMA integrity_check").unwrap();
    let said = check.query_map([], |row| row.get::<_, String>(0)).unwrap();
    let said: Vec<_> = said.map(Result::unwrap).collect();
    assert_eq!(said, ["ok"]);

    let entries = entries(store);
    let last = u64::try_from(entries.len()).unwrap();
    let numbers = entries.iter().map(|entry| entry.sequence);
    assert!(numbers.eq(1..=last), "{entries:#?}");

    let reader = open_to_read(store, "checker", &[SHAPE, SUBJECT_SHAPE]).unwrap();
    // It stands still, so the check has all the time that it needs.
    let clock = SimulatedClock::starting_at(UNIX_EPOCH).clock();
    let second = Duration::from_secs(1);
    let checked = check_chain(&reader, ChainPlace::BEGINNING, second, &clock);
    assert_eq!(
        (&*checked.breaks, &checked.stopped),
        (&[][..], &Stopped::End)
    );
    let head = checked.reached.unwrap();
    assert_eq!(head.sequence, last);

    let mut lines = Vec::new();
    let count = export(&reader, &Filter::default(), Format::JsonLines, &mut lines).unwrap();
    assert_eq!(count, last);
    let lines = String::from_utf8(lines).unwrap();
    let lines: Vec<Json> = lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), entries.len());
    let mut before = lines[0]["previous_hash"].clone();
    for (line, entry) in lines.iter().zip(&entries) {
        assert_eq!(line["sequence"], entry.sequence);
        assert_eq!(
            (&line["kind"], &line["body"]),
            (&Json::from(&*entry.kind), &Json::from(&*entry.body))
        );
        assert_eq!(line["previous_hash"], before, "{line}");
        before = line["hash"].clone();
    }
    assert_eq!(before, head.hash.to_string());
    entries
}
