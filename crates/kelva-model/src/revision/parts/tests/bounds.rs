//! That no row makes a reader take more memory or time than a right one does, whatever somebody has written into it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::Connection;

use super::*;
use crate::revision::read_record;

/// The number of the head.
const HEAD: u64 = 4;

fn altered<T>(part: Part) -> Result<T, Unreadable> {
    let revision = HEAD;
    Err(Unreadable::Altered { revision, part })
}

const OF_DRIVERS: Part = Part::Section(Section::Drivers);

/// The names are asked for once, and nobody who finds a row by its revision takes one that only the table has.
///
/// SQLite gets less memory than the value has. The limit is for the whole process, and nobody can raise it again. Each test
/// has a process of its own.
#[test]
fn a_value_of_any_length_in_a_row_is_not_taken_out_of_the_store() {
    const LONG: usize = 8_000_000;
    let (name, digest) = (
        format!("hex(zeroblob({LONG} / 2))"),
        format!("zeroblob({LONG})"),
    );
    let rows = [
        (&*name, "'_'", "NULL"),
        ("'drivers'", &*name, "NULL"),
        ("'drivers'", "'_'", &*digest),
    ];
    let after = |does: &dyn Fn(&Hand)| {
        let site = site();
        does(&Hand::of(&site.folder));
        site
    };
    let puts = rows.map(|(section, part, digest)| {
        format!("INSERT INTO model_revision_part VALUES (5, {section}, {part}, {digest})")
    });
    let named = [&puts[0], &puts[1]].map(|puts| after(&|hand| hand.does(puts)));
    let sites = puts.map(|puts| after(&|hand| hand.does_beside("by_part", &puts)));
    let mut old = after(&|hand| {
        hand.does(&format!(
            "UPDATE model_revision_part SET digest = {digest} WHERE revision = 1 AND section = 'drivers'"
        ));
    });
    let other = Connection::open_in_memory().unwrap();
    let limit = format!("PRAGMA hard_heap_limit = {}", LONG * 3 / 4);
    let set: i64 = other.query_row(&limit, [], |row| row.get(0)).unwrap();
    assert_eq!(set as usize, LONG * 3 / 4);
    for mut site in named {
        assert_eq!(
            read(&mut site.writer, HEAD).map(drop),
            altered(Part::Record)
        );
    }
    let digests = |moment: &Transaction<'_>| read_record(moment, HEAD).map(|it| it.digests);
    for (mut site, row) in sites.into_iter().zip(rows) {
        let looks = site.writer.read(|moment| {
            let (revision, part) = (5, Part::Record);
            let next = Digests {
                revision,
                ..digests(moment)?
            };
            let under_it = expect_its_changes(moment, &next);
            assert_eq!(under_it, Err(Unreadable::Altered { revision, part }));
            Ok::<_, Unreadable>(expect_none_later(moment, Some(HEAD)))
        });
        let (revision, part) = (5, None);
        let later = NotPublished::NamedLater { revision, part };
        assert_eq!(looks, Ok(Err(later)), "{row:?}");
    }
    let list = |moment: &Transaction<'_>| list(moment, &digests(moment)?, Section::Drivers);
    assert_eq!(old.writer.read(list).map(drop), altered(OF_DRIVERS));
}

/// How many steps SQLite takes for it, and what comes out.
fn steps<T>(site: &Site, does: impl FnOnce(&Transaction<'_>) -> T) -> (u64, T) {
    let count = Arc::new(AtomicU64::new(0));
    let mut other = Connection::open(site.folder.file()).unwrap();
    let counts = Arc::clone(&count);
    let counts = move || {
        counts.fetch_add(1, Ordering::Relaxed);
        false
    };
    other.progress_handler(1, Some(counts)).unwrap();
    let got = does(&other.transaction().unwrap());
    (count.load(Ordering::Relaxed), got)
}

/// Names of two characters that no part can have, each emptied under this number.
fn puts_names(site: &Site, count: u32, number: u64) {
    let names = ('A'..='Z').flat_map(|one| ('!'..='~').map(move |other| (one, other)));
    let names = names
        .filter(|(_, other)| *other != '\'')
        .take(count as usize);
    let rows: Vec<_> = names
        .map(|(one, other)| format!("({number}, 'drivers', '{one}{other}', NULL)"))
        .collect();
    assert_eq!(rows.len(), count as usize);
    let puts = format!("INSERT INTO model_revision_part VALUES {}", rows.join(","));
    Hand::of(&site.folder).does(&puts);
}

/// A list ends after the most names that there can be and one more, and the refusal of a later one after the first.
#[test]
fn however_many_names_there_are_no_more_are_looked_at_than_there_can_be() {
    for number in [2, 5] {
        let [few, many] = [1_200, 2_400].map(|count| {
            let site = site();
            puts_names(&site, count, number);
            let digests = |moment: &Transaction<'_>| read_record(moment, HEAD).unwrap().digests;
            let list = steps(&site, |moment| {
                list(moment, &digests(moment), Section::Drivers).map(drop)
            });
            let later = steps(&site, |moment| expect_none_later(moment, Some(HEAD)));
            (list, later)
        });
        assert_eq!(few.0.1, altered(OF_DRIVERS));
        let (revision, part) = (number, None);
        let later = NotPublished::NamedLater { revision, part };
        let is_later = if number > HEAD { Err(later) } else { Ok(()) };
        assert_eq!(few.1.1, is_later);
        assert_eq!(few, many, "{number}");
    }
}

/// Every name that a part can have, and one that none can.
#[test]
fn a_list_with_each_name_there_can_be_is_read_and_one_with_a_name_more_is_not() {
    let site = site();
    let alphabet = "0123456789abcdefghjkmnpqrstvwxyz";
    let names = alphabet
        .chars()
        .flat_map(|one| alphabet.chars().map(move |other| format!("{one}{other}")));
    let rows: Vec<_> = names
        .map(|name| format!("(1, 'drivers', '{name}', NULL)"))
        .collect();
    assert_eq!(rows.len() + 1, MOST_PARTS);
    let puts = "INSERT OR IGNORE INTO model_revision_part VALUES";
    Hand::of(&site.folder).does(&format!("{puts} {}", rows.join(",")));
    let mut site = site;
    assert_eq!(read(&mut site.writer, HEAD).map(drop), Ok(()));
    puts_names(&site, 1, 2);
    let more = read(&mut site.writer, HEAD).map(drop);
    assert_eq!(more, altered(OF_DRIVERS));
}
