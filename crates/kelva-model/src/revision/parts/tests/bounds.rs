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

/// Under a number above that of the head, under its own and under an older one, for a part that is there and an emptied one.
#[test]
fn a_name_that_is_too_long_by_one_byte_is_an_error_wherever_somebody_looks_at_it() {
    let longest = Section::ALL.map(Section::name);
    let longest = longest.into_iter().max_by_key(|name| name.len()).unwrap();
    assert!(longest.len() < 32);
    for (number, text) in [5, HEAD, 2]
        .into_iter()
        .flat_map(|number| [(number, None), (number, Some(r#"{"point":{"AHU-1":{}}}"#))])
    {
        let after = |section: &str, part: &str| {
            let mut site = site();
            Hand::of(&site.folder).names(number, section, part, text);
            let head = read(&mut site.writer, HEAD).map(drop);
            let next = publish_on(&mut site.writer, Some(HEAD), &[]).map(drop);
            (head, next)
        };
        let refuses = |why: NotPublished| Err(ChangeError::NotStored(why));
        for part in ["00 ", "zzz"] {
            let (head, next) = after("drivers", part);
            assert_eq!(head, altered(OF_DRIVERS), "{number} {part}");
            assert_eq!(next, refuses(head.unwrap_err().into()));
        }
        for section in [format!("{longest}s"), "s".repeat(33)] {
            let (head, next) = after(&section, "_");
            let (revision, part) = (number, None);
            let expected = match number {
                5 => (Ok(()), refuses(NotPublished::NamedLater { revision, part })),
                HEAD => {
                    let altered = altered::<()>(Part::Record);
                    (altered.clone(), refuses(altered.unwrap_err().into()))
                }
                // It is in no section of any revision, and nobody looks at it.
                _ => (Ok(()), Ok(())),
            };
            assert_eq!((head, next), expected, "{number} {section}");
        }
    }
}

/// Only whoever walks through the names has a long one in memory: SQLite reads the entry of the index once to compare it.
/// Nobody else has any of a value that is too long.
///
/// The limit is for the whole process, and nobody can raise it again. Each test has a process of its own.
#[test]
fn a_value_of_any_length_in_a_row_is_not_taken_out_of_the_store() {
    const LONG: usize = 8_000_000;
    let after = |does: &str| {
        let site = site();
        Hand::of(&site.folder).does(does);
        site
    };
    let (name, digest) = (
        format!("hex(zeroblob({LONG} / 2))"),
        format!("zeroblob({LONG})"),
    );
    let rows = [
        (&*name, "'_'", "NULL"),
        ("'drivers'", &*name, "NULL"),
        ("'drivers'", "'_'", &*digest),
    ];
    let mut sites = rows.map(|(section, part, digest)| {
        after(&format!(
            "INSERT INTO model_revision_part VALUES (5, {section}, {part}, {digest})"
        ))
    });
    let mut old = after(&format!(
        "UPDATE model_revision_part SET digest = {digest} WHERE revision = 1 AND section = 'drivers'"
    ));
    let limit = |most: usize| {
        let other = Connection::open_in_memory().unwrap();
        let sets = format!("PRAGMA hard_heap_limit = {most}");
        let set: i64 = other.query_row(&sets, [], |row| row.get(0)).unwrap();
        assert_eq!(set as usize, most);
    };
    limit(LONG * 7 / 4);
    let walked = read(&mut sites[1].writer, HEAD).map(drop);
    assert_eq!(walked, altered(OF_DRIVERS));
    limit(LONG * 3 / 4);
    let digests = |moment: &Transaction<'_>| read_record(moment, HEAD).map(|it| it.digests);
    for (site, row) in sites.iter_mut().zip(rows) {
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
