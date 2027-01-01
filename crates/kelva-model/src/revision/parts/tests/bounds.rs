//! That no row makes a reader take more memory or time than a right one does, whatever somebody has written into it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::Connection;

use super::*;
use crate::load::HEAVIEST_LOAD;
use crate::plan::tests::RULES;
use crate::plan::{PlanRefused, plan_of, to_publish_of};
use crate::revision::read_record;
use crate::rollback::{NotReversed, reverse_of};
use crate::rows::Rows;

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

/// A part with this many objects, each in the one before it up to the depth that there may be. It has a kind of record
/// without a row too, so whoever builds it says that it is altered.
fn heavy(site: &Site, objects: usize) -> usize {
    const DEEP: usize = 25;
    let one = format!("{}0{}", r#"{"":"#.repeat(DEEP), "}".repeat(DEEP));
    let all = vec![&*one; objects.div_ceil(DEEP)].join(",");
    let key = pt(9);
    let text = format!(r#"{{"device":{{}},"point":{{"{key}":{{"range":[{all}]}}}}}}"#);
    let hand = Hand::of(&site.folder);
    hand.names(HEAD, "drivers", &part_of(&key).to_string(), Some(&text));
    hand.fits(HEAD);
    crate::load::weight(&text)
}

/// For the head, and for an older one that a publish counts.
#[test]
fn what_a_head_takes_in_memory_is_worked_out_before_anything_of_it_is_built() {
    let mut site = site();
    heavy(&site, 100);
    let of = Part::OfSection(Section::Drivers, part_of(&pt(9)));
    let digests = site.writer.read(|moment| read_record(moment, HEAD));
    let digests = digests.unwrap().digests;
    let mut weight = |sections: &[Section], most| {
        let read =
            |moment: &Transaction<'_>| Rows::of(moment, Some(&digests)).weight_of(sections, most);
        site.writer.read(read)
    };
    let drivers = weight(&[Section::Drivers], 0).unwrap();
    assert_eq!(weight(&[Section::Drivers], drivers - 1), Ok(drivers));
    assert_eq!(weight(&[Section::Drivers], drivers), altered(of));
    let whole = weight(&Section::ALL, 0).unwrap();
    let mut base = |most| {
        let too_large = |by| PlanRefused::TooLarge { by };
        let read = |moment: &Transaction<'_>| Base::read_within(moment, most, too_large);
        site.writer.read(read).map(drop)
    };
    // The sections behind it count as well.
    for most in [0, drivers - 1] {
        let by = whole - most;
        assert_eq!(base(most), Err(PlanRefused::TooLarge { by }));
    }
    let is_altered = PlanRefused::Unreadable(altered::<()>(of).unwrap_err());
    assert_eq!(base(drivers), Err(is_altered));
}

/// By the limit of the node, with less than 3 MB of text in one part.
#[test]
fn a_head_that_would_take_more_memory_than_there_may_be_is_neither_planned_nor_rolled_back() {
    let mut site = site();
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Heater" }]]));
    let plan = site.writer.read(|moment| plan_of(&RULES, moment, draft.id));
    let plan = plan.unwrap().0.token;
    let of_drivers = heavy(&site, 480_000);
    assert!(of_drivers > HEAVIEST_LOAD * 4 / 3);
    let refusals = site.writer.read(|moment| {
        Ok::<_, StoreError>((
            plan_of(&RULES, moment, draft.id).map(drop),
            to_publish_of(&RULES, moment, &plan).map(drop),
            reverse_of(&RULES, moment, HEAD, HEAD).map(drop),
        ))
    });
    let (planned, published, rolled_back) = refusals.unwrap();
    let Err(PlanRefused::TooLarge { by }) = planned else {
        panic!("{planned:?}");
    };
    assert!(by > of_drivers - HEAVIEST_LOAD);
    assert_eq!(published, Err(PlanRefused::TooLarge { by }));
    let of_several = false;
    assert_eq!(rolled_back, Err(NotReversed::TooLarge { by, of_several }));
}
