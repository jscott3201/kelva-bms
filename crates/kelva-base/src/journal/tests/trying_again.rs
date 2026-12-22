//! Changes that wait, and the second try of one.

use std::fs;

use super::*;

/// A change that waits for the disk: a record and its entry. A second try looks for the record first.
struct Waiting {
    words: &'static str,
    entry: Entry,
    was_tried: bool,
}

impl Waiting {
    fn new(words: &'static str) -> Self {
        Self {
            words,
            entry: entry(words),
            was_tried: false,
        }
    }

    fn try_it(&mut self, change: &Transaction<'_>) -> Result<(), NotAppended> {
        let is_there = "SELECT EXISTS (SELECT 1 FROM base_note WHERE words = ?)";
        let is_there: bool = change
            .query_row(is_there, [self.words], |row| row.get(0))
            .map_err(StoreError::from)?;
        if is_there {
            return Ok(());
        }
        note(change, self.words)?;
        let append = if self.was_tried { append_late } else { append };
        self.was_tried = true;
        append(change, &self.entry).map(drop)
    }
}

/// The log of the store is gone right after the first try. It comes back with everything in it, or it never does.
#[test]
fn a_second_try_leaves_one_entry_whether_the_first_was_stored_or_not() {
    for is_there in [true, false] {
        let folder = Folder::new();
        let (_store, mut writer) = open(&folder);
        // So that the tables are there without the log.
        drop(other(&folder, "PRAGMA wal_checkpoint(PASSIVE)"));
        let away = folder.file().with_file_name("away");
        let mut waiting = Waiting::new("one");
        let first = writer.change(|change| {
            waiting.try_it(change)?;
            fs::rename(folder.log(), &away).map_err(|error| StoreError::from(error).into())
        });
        assert_eq!(
            first,
            Err(ChangeError::<NotAppended>::NotKnown(StoreError::Gone))
        );
        if is_there {
            fs::rename(&away, folder.log()).unwrap();
        }
        let left = folder.as_after_a_kill();
        let (_store, mut writer) = open(&left);
        for _ in 0..2 {
            writer.change(|change| waiting.try_it(change)).unwrap();
        }
        assert_eq!(words(&left), numbered(&["one"]), "{is_there}");
        assert_eq!(notes(&left), ["one"], "{is_there}");
        store_both(&mut writer, "two").unwrap();
        assert_eq!(words(&left), numbered(&["one", "two"]), "{is_there}");
    }
}

/// Three changes wait. The entry of the one in the middle is too big, and that is found inside its transaction.
#[test]
fn an_entry_that_is_refused_gives_up_its_own_change_and_no_other() {
    #[derive(Debug, PartialEq)]
    enum GivenUp {
        Entry(NotAnEntry),
        Journal(NotAppended),
    }
    impl From<StoreError> for GivenUp {
        fn from(error: StoreError) -> Self {
            Self::Journal(error.into())
        }
    }
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let stamps = stamps().1;
    let long = "long ".repeat(LONGEST_BODY);
    let mut refused = Vec::new();
    for words in ["one", &long, "three"] {
        let changed = writer.change(|change| {
            note(change, words)?;
            let entry = Entry::of(act(&stamps, json!({ "words": words })));
            append(change, &entry.map_err(GivenUp::Entry)?).map_err(GivenUp::Journal)
        });
        refused.extend(changed.err());
    }
    let too_big = NotAnEntry::TooBig {
        kind: "base.example.seen",
        cap: Cap::Body,
        found: long.len() + r#"{"words":""}"#.len(),
    };
    assert_eq!(refused, [ChangeError::NotStored(GivenUp::Entry(too_big))]);
    assert_eq!(words(&folder), numbered(&["one", "three"]));
    assert_eq!(notes(&folder), ["one", "three"]);
}
