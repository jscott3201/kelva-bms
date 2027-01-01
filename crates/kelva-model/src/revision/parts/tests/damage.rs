//! Every kind of damage, and everybody who reads.

use super::*;
use crate::revision::{head, last_changes, read_record};
use crate::rows::{HeadNotRead, HeadRows, RowId, Rows};

/// What everybody who reads what a revision says in `drivers` gets, and whoever asks who has changed the first point last.
fn readers(site: &mut Site, revision: u64) -> Vec<(&'static str, Result<(), Unreadable>)> {
    let row = RowId {
        record: "point".to_owned(),
        key: pt(1),
    };
    let only = [Section::Drivers];
    let of_the_head = |moment: &Transaction<'_>| {
        let rows = HeadRows::read(moment, &only).map_err(|error| match error {
            HeadNotRead::Unreadable(error) => error,
            other => panic!("{other}"),
        });
        vec![
            ("the head", head(moment).map(drop)),
            ("the base of the next one", Base::read(moment).map(drop)),
            ("the rows of the head", rows.map(drop)),
        ]
    };
    let of_any = |moment: &Transaction<'_>, of: &Digests| {
        let rows = || Rows::of(moment, Some(of));
        let section = rows::section(moment, Some(of), Section::Drivers, |_| Ok(()));
        vec![
            ("the rows of a section", section.map(drop)),
            ("a row", rows().row(&declared::POINT, &pt(1)).map(drop)),
            ("a row anywhere", rows().row_in(&only, &row).map(drop)),
            (
                "what it weighs",
                rows().weight_of(&only, usize::MAX).map(drop),
            ),
            ("all rows", rows().all().map(drop)),
        ]
    };
    let read = |moment: &Transaction<'_>| {
        let mut all = vec![("a revision", revision::read(moment, revision).map(drop))];
        if revision == 4 {
            all.extend(of_the_head(moment));
        }
        // When the row cannot be read, nobody gets further than that.
        if let Ok(record) = read_record(moment, revision) {
            all.extend(of_any(moment, &record.digests));
            let last = last_changes(moment, &record.digests, [&row])?;
            let is_known = last[&row].site_revision.is_some();
            let nobody = Unreadable::NeverPublished(revision);
            all.push((WHO, is_known.then_some(()).ok_or(nobody)));
        }
        Ok::<_, StoreError>(all)
    };
    site.writer.read(read).unwrap()
}

/// Its error names nothing: nobody can say.
const WHO: &str = "who has changed a row last";

/// What is done to the store, and the part of the head that an error names. Then the revisions that can still be read.
type Case<'a> = (&'a str, &'a dyn Fn(&Hand), Part, &'a [u64]);

/// Alters the site in each of these ways, and holds what every reader gets against what was published.
fn hold(cases: &[Case<'_>]) {
    let mut as_published = site();
    let published = [1, 2, 3, 4].map(|number| read(&mut as_published.writer, number).unwrap());
    for (what, does, part, still) in cases {
        let mut site = as_published.copy();
        assert!(readers(&mut site, 4).iter().all(|(_, got)| got.is_ok()));
        does(&Hand::of(&site.folder));
        let stored = everything(&site.folder);
        for revision in 1..=4 {
            let got = read(&mut site.writer, revision);
            if still.contains(&revision) {
                assert!(
                    got.as_ref() == Ok(&published[revision as usize - 1]),
                    "{what}: {got:?}"
                );
                let all = readers(&mut site, revision);
                assert!(all.iter().all(|(_, got)| got.is_ok()), "{what}: {all:?}");
                continue;
            }
            let altered = Unreadable::Altered {
                revision,
                part: *part,
            };
            for (reader, got) in readers(&mut site, revision) {
                let got = got.unwrap_err();
                if revision == 4 && reader != WHO {
                    assert_eq!(got, altered, "{what}: {reader}");
                }
            }
        }
        // Neither with nothing new nor with another one for all that the section has.
        let altered = Unreadable::Altered {
            revision: 4,
            part: *part,
        };
        for sections in [vec![], vec![drivers([(pt(7), "Valve")])]] {
            let next = publish_on(&mut site.writer, Some(4), &sections);
            assert_eq!(next, refused(altered.clone().into()), "{what}");
        }
        assert_eq!(everything(&site.folder), stored, "{what}");
    }
}

const ROWS: &str = "model_revision_part WHERE section = 'drivers' AND";

#[test]
fn a_part_that_is_missing_or_altered_is_an_error_and_never_a_shorter_section() {
    let of = |key: &str| Part::OfSection(Section::Drivers, part_of(key));
    let text = |does: &str, name: &str| {
        let does = format!("{does} WHERE document LIKE '%{name}%'");
        move |hand: &Hand| hand.does(&does)
    };
    let sets = |to: &str, name: &str| {
        text(
            &format!("UPDATE model_section_part SET document = {to}"),
            name,
        )
    };
    let gone = text("DELETE FROM model_section_part", "Blower");
    let other = sets("replace(document, 'Blower', 'Heater')", "Blower");
    let longer = sets("document || ' '", "Blower");
    let nothing = sets("'{}'", "Blower");
    let no_text = sets("CAST(x'ff' AS TEXT)", "Blower");
    let long = sets("CAST(zeroblob(9000000) AS TEXT)", "Blower");
    let of_all = sets("replace(document, 'Fan 4', 'Fan 5')", "Fan 4");
    let swapped = |hand: &Hand| {
        let [one, two] = [point(&pt(1), "Blower"), point(&pt(2), "Pump")];
        hand.does(&format!(
            "UPDATE model_section_part SET document = iif(document = '{one}', '{two}', '{one}') \
             WHERE document IN ('{one}', '{two}')"
        ));
    };
    let digest = text(
        "UPDATE model_section_part SET digest = zeroblob(32)",
        "Blower",
    );
    hold(&[
        ("gone", &gone, of(&pt(1)), &[1, 2]),
        ("another text", &other, of(&pt(1)), &[1, 2]),
        ("a longer text", &longer, of(&pt(1)), &[1, 2]),
        ("no record", &nothing, of(&pt(1)), &[1, 2]),
        ("bytes that are no text", &no_text, of(&pt(1)), &[1, 2]),
        ("longer than any document", &long, of(&pt(1)), &[1, 2]),
        (
            "the texts of two parts are swapped",
            &swapped,
            of(&pt(1)),
            &[1, 2],
        ),
        ("under another digest", &digest, of(&pt(1)), &[1, 2]),
        ("a part that every revision has", &of_all, of(NAMED), &[]),
    ]);
}

/// With every digest right, as by somebody who knows how the node makes them. A reader of one record would not find the
/// one that is in the wrong part.
#[test]
fn a_part_that_no_node_writes_is_an_error_also_when_every_digest_is_right() {
    let (one, two) = (pt(1), pt(2));
    let of = Part::OfSection(Section::Drivers, part_of(&two));
    let says = |text: String| {
        let name = part_of(&pt(2)).to_string();
        move |hand: &Hand| {
            hand.names(4, "drivers", &name, Some(&text));
            hand.fits(4);
        }
    };
    let right = says(point(&two, "Valve"));
    let mut site = site();
    right(&Hand::of(&site.folder));
    assert!(readers(&mut site, 4).iter().all(|(_, got)| got.is_ok()));
    let fan = json!({ "name": "Fan" });
    let [
        other,
        among,
        name,
        none_of_one,
        no_row,
        no_rows,
        null,
        no_object,
    ] = [
        json!({ "point": { &one: &fan } }),
        json!({ "device": { &two: &fan }, "point": { &two: &fan, &one: &fan } }),
        json!({ "point": { NAMED: &fan } }),
        json!({ "device": {}, "point": { &two: &fan } }),
        json!({ "point": {} }),
        json!({ "point": [] }),
        json!({ "point": { &two: { "name": null } } }),
        json!([]),
    ]
    .map(|text| says(text.to_string()));
    let without_id = |hand: &Hand| {
        hand.names(4, "drivers", "_", Some(&point(&pt(1), "Fan")));
        hand.fits(4);
    };
    let of_names = Part::OfSection(Section::Drivers, PartName::WITHOUT_ID);
    let still = &[1, 2, 3][..];
    hold(&[
        ("a record of another part", &other, of, still),
        ("one among others", &among, of, still),
        ("a record without an id", &name, of, still),
        (
            "one with an id in the part of the names",
            &without_id,
            of_names,
            still,
        ),
        ("a kind of record without a row", &none_of_one, of, still),
        ("no row at all", &no_row, of, still),
        ("a record that is a list", &no_rows, of, still),
        ("a null", &null, of, still),
        ("no object", &no_object, of, still),
    ]);
}

#[test]
fn a_list_that_is_not_that_of_its_section_is_an_error() {
    let part = Part::Section(Section::Drivers);
    let does = |sql: String| move |hand: &Hand| hand.does(&sql);
    let gone = |revision: u64, key: &str| {
        let name = part_of(key);
        does(format!(
            "DELETE FROM {ROWS} revision = {revision} AND part = '{name}'"
        ))
    };
    let [of_all, own, emptied] = [gone(1, NAMED), gone(4, &pt(2)), gone(2, &pt(3))];
    let later = does(format!(
        "UPDATE model_revision_part SET revision = 9 {}",
        "WHERE digest IS NULL"
    ));
    let filled = |hand: &Hand| {
        let name = part_of(&pt(3)).to_string();
        hand.names(2, "drivers", &name, Some(&point(&pt(3), "Fan 3")));
    };
    let older = |hand: &Hand| {
        let name = part_of(&pt(1)).to_string();
        hand.names(3, "drivers", &name, Some(&point(&pt(1), "Fan 1")));
    };
    let swapped = |hand: &Hand| {
        let first = part_of(&pt(3)).to_string();
        hand.names(1, "drivers", &first, Some(&point(NAMED, "Fan 4")));
        hand.names(1, "drivers", "_", Some(&point(&pt(3), "Fan 3")));
    };
    let new = |hand: &Hand| {
        let text = point(&pt(7), "Fan 7");
        hand.names(1, "drivers", &part_of(&pt(7)).to_string(), Some(&text));
    };
    let no_digest = does(format!(
        "UPDATE model_revision_part SET digest = x'00' {}",
        "WHERE revision = 4"
    ));
    hold(&[
        (
            "a row that every revision needs is gone",
            &of_all,
            part,
            &[],
        ),
        ("its own row is gone", &own, part, &[1, 2, 3]),
        ("the row that empties a part is gone", &emptied, part, &[1]),
        ("that row has a later number", &later, part, &[1]),
        ("that row has a part", &filled, part, &[1]),
        (
            "a row has the digest of an older part",
            &older,
            part,
            &[1, 2],
        ),
        ("the digests of two rows are swapped", &swapped, part, &[]),
        ("a row under an old number is new", &new, part, &[]),
        ("a digest is none", &no_digest, part, &[1, 2, 3]),
    ]);
}

/// Each digest is right, that of the list and that of what the revision changed.
#[test]
fn a_list_with_an_empty_part_or_with_a_name_that_no_part_can_have_is_an_error() {
    let part = Part::Section(Section::Drivers);
    let with = |number: u64, name: &'static str, text: &'static str| {
        move |hand: &Hand| {
            hand.names(number, "drivers", name, Some(text));
            (number..=4).for_each(|it| hand.fits(it));
        }
    };
    let empty = with(4, "zz", "{}");
    let fan = r#"{"point":{"AHU-1":{"name":"Fan"}}}"#;
    let names = ["", "3", "3kk", "3K", "u1", "__", "81 ", "é"];
    let bad = names.map(|name| with(4, name, fan));
    let old = with(1, "u1", fan);
    let long = |hand: &Hand| {
        hand.names(4, "drivers", &"z".repeat(1_000_000), Some(fan));
        hand.fits(4);
    };
    let no_text = |hand: &Hand| {
        hand.names(4, "drivers", "zz", Some(fan));
        hand.does("UPDATE model_revision_part SET part = CAST(x'ff' AS TEXT) WHERE part = 'zz'");
    };
    let mut cases: Vec<Case<'_>> = vec![
        ("an empty part", &empty, part, &[1, 2, 3]),
        ("a long name", &long, part, &[]),
        ("bytes that are no text", &no_text, part, &[1, 2, 3]),
        ("a name of an old revision", &old, part, &[]),
    ];
    let bad = names.iter().zip(&bad);
    // Nobody goes on from one that is too long, so it is in the way of the older ones too.
    cases.extend(bad.map(|(name, does)| {
        let still: &[u64] = if name.len() > 2 { &[] } else { &[1, 2, 3] };
        (*name, does as &dyn Fn(&Hand), part, still)
    }));
    hold(&cases);
}

/// Nobody can say which row it is, so the revision alone is named.
#[test]
fn rows_that_are_not_what_the_revision_says_that_it_changed_are_an_error() {
    let emptied = |section: &'static str, name: &'static str| {
        move |hand: &Hand| hand.names(4, section, name, None)
    };
    let more = emptied("drivers", "zz");
    let elsewhere = emptied("settings", "zz");
    let nowhere = emptied("motors", "zz");
    let no_name = emptied("drivers", "u1");
    let fits = |hand: &Hand| {
        hand.names(4, "motors", "zz", None);
        hand.fits(4);
    };
    // The newest row of either part is the same as before.
    let moved = |hand: &Hand| {
        let sets =
            "UPDATE model_revision_part SET revision = 7 - revision WHERE revision IN (3, 4)";
        hand.does(sets);
    };
    let column = |hand: &Hand| {
        hand.does("UPDATE model_revision SET changed_parts = zeroblob(32) WHERE number = 4");
        hand.record_fits(4);
    };
    let record = Part::Record;
    hold(&[
        ("a row more", &more, record, &[1, 2, 3]),
        (
            "a row more in a section that is not read",
            &elsewhere,
            record,
            &[1, 2, 3],
        ),
        ("a row of no section", &nowhere, record, &[1, 2, 3]),
        (
            "a row of no section, with its digest",
            &fits,
            record,
            &[1, 2, 3],
        ),
        ("a row of no part", &no_name, record, &[1, 2, 3]),
        ("two rows have each other's number", &moved, record, &[1, 2]),
        ("another digest of them", &column, record, &[1, 2, 3]),
    ]);
}

/// The row, then the list of each section, then what the revision changed, then the digests of the parts, and then what is
/// in them.
#[test]
fn of_two_kinds_of_damage_the_error_is_that_of_the_one_that_is_looked_at_first() {
    let of = |section, key: &str| Part::OfSection(section, part_of(key));
    let row = |hand: &Hand| hand.does("UPDATE model_revision SET summary = 'x' WHERE number = 4");
    let list = |hand: &Hand| {
        hand.does("DELETE FROM model_revision_part WHERE section = 'access' AND part = '_'")
    };
    let changes = |hand: &Hand| hand.names(4, "drivers", "zz", None);
    let text =
        |hand: &Hand| hand.does("DELETE FROM model_section_part WHERE document LIKE '%Pump%'");
    let key = |hand: &Hand| {
        // It is in a part that comes before the one without a text.
        let name = part_of(&pt(1)).to_string();
        hand.names(4, "drivers", &name, Some(&point(&pt(3), "Fan")));
        hand.fits(4);
    };
    let of_access = Part::Section(Section::Access);
    let (drivers, access) = (Section::Drivers, Section::Access);
    let role =
        |hand: &Hand| hand.does("DELETE FROM model_section_part WHERE document LIKE '%operator%'");
    for (what, does, part) in [
        ("row, list", [&row as &dyn Fn(&Hand), &list], Part::Record),
        ("list, changes", [&list, &changes], of_access),
        (
            "list, a part of a section before",
            [&list, &text],
            of_access,
        ),
        ("changes, part", [&changes, &text], Part::Record),
        ("text, key", [&key, &text], of(drivers, &pt(2))),
        ("two sections", [&role, &text], of(drivers, &pt(2))),
        ("the other section", [&role, &role], of(access, "operator")),
    ] {
        let mut site = site();
        let hand = Hand::of(&site.folder);
        does.iter().for_each(|does| does(&hand));
        let altered = Unreadable::Altered { revision: 4, part };
        assert_eq!(read(&mut site.writer, 4), Err(altered.clone()), "{what}");
        let base = site.writer.read(Base::read);
        assert_eq!(base, Err(altered), "{what}");
    }
}

/// So that a section of any size is no allocation of any size. The gate cannot build one of 128 MiB.
#[test]
fn a_section_with_more_text_than_any_has_is_refused_by_its_name() {
    let mut site = site();
    let found = site.writer.read(|moment| {
        let record = read_record(moment, 4)?;
        let lists = Lists::read(moment, &record.digests, [Section::Drivers])?;
        let length = lists.document(moment, Section::Drivers)?.length();
        let texts = |most| lists.texts(moment, Section::Drivers, most).map(drop);
        Ok::<_, Unreadable>([texts(length), texts(length - 1), texts(0)])
    });
    let part = Part::Section(Section::Drivers);
    let altered = Err(Unreadable::Altered { revision: 4, part });
    assert_eq!(found.unwrap(), [Ok(()), altered.clone(), altered]);
    assert_eq!(MOST_TEXT, 134_217_728);
}
