//! Which part a record is in, and exactly which bytes are digested.

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::id::{EntityId, EntityKind};
use proptest::collection::btree_map;
use proptest::prelude::*;
use proptest::sample::{Index, select};
use serde_json::json;

use super::*;
use crate::canonical::{MAX_BYTES, MAX_VALUES, Reason, Refused};

/// The digest of `{}`.
const NOTHING: &str = "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a";

/// The digests of the parts below.
const ROLES: &str = "f2a28d6f403a367bc61a58955d87084a949f25faa0092a7af48e027436344f69";
const FAN: &str = "06365146aaed4b84f24c33b19ef12697631a729b55fb0ec632976d852c96d0aa";

/// The id with this prefix that ends in `end`.
fn id(prefix: &str, end: &str) -> String {
    format!("{prefix}_01{}{end}", "0".repeat(22))
}

fn name(text: &str) -> PartName {
    text.parse().unwrap()
}

fn cut(document: &Value) -> SectionParts {
    SectionParts::cut(document).unwrap()
}

/// Each part as its name, its text and its digest.
fn shown_of(parts: &SectionParts) -> Vec<(String, String, String)> {
    let shown = |(name, part): (&PartName, &SectionPart)| {
        let digest = part.digest().to_string();
        (name.to_string(), part.text().to_owned(), digest)
    };
    parts.parts().iter().map(shown).collect()
}

#[test]
fn a_record_is_in_the_part_that_the_first_id_in_its_key_ends_in() {
    let [point, other] = [id("pt", "3k"), id("pt", "7q")];
    assert!(point.parse::<EntityId>().is_ok());
    let digits = &point[3..];
    for (key, part) in [
        (point.clone(), "3k"),
        (format!("rule/{point}"), "3k"),
        (format!("{point}/input"), "3k"),
        (format!("A{point}B"), "3k"),
        (format!("{point}\u{e9}"), "3k"),
        (format!("{point}/{other}"), "3k"),
        (format!("{other}/{point}"), "7q"),
        // No kind of entity has this prefix.
        (format!("zz_{digits}"), "3k"),
        // No id begins like this, because it would have more than 128 bits.
        (format!("pt_8{}", &digits[1..]), "3k"),
        // What looks like one comes first, and is none.
        (format!("{point}0/{other}"), "7q"),
        (format!("{point}0"), "_"),
        (format!("{point}_cool"), "_"),
        // The same letter as above, written as an `e` and an accent.
        (format!("{point}e\u{301}"), "_"),
        (format!("0{point}"), "_"),
        (format!("x_{point}"), "_"),
        (point[..28].to_owned(), "_"),
        (format!("PT_{digits}"), "_"),
        (format!("p1_{digits}"), "_"),
        (format!("pt-{digits}"), "_"),
        // One word of as many characters as an id has.
        (format!("pt0{digits}"), "_"),
        (format!("pt_0A{}", &digits[2..]), "_"),
        (format!("pt_0l{}", &digits[2..]), "_"),
        (format!("pt_0_{}", &digits[2..]), "_"),
        ("site.time_zone".to_owned(), "_"),
        ("AHU-0001/supply_air_temperature".to_owned(), "_"),
        ("_".to_owned(), "_"),
        (String::new(), "_"),
    ] {
        assert_eq!(PartName::of_key(&key).to_string(), part, "{key}");
    }
}

/// Every name that there is.
fn names() -> Vec<PartName> {
    let digits = || (0..=u8::MAX).filter(|byte| is_ulid_character(*byte));
    let of_ids = digits().flat_map(|one| digits().map(move |other| PartName([one, other])));
    let mut names: Vec<_> = of_ids.chain([PartName::WITHOUT_ID]).collect();
    names.sort_unstable();
    names
}

#[test]
fn a_part_has_one_of_1025_names_and_they_are_in_the_order_of_their_texts() {
    let names = names();
    assert_eq!(names.len(), 1025);
    assert_eq!(names.len(), MOST_PARTS);
    let texts: Vec<_> = names.iter().map(PartName::to_string).collect();
    assert!(texts.is_sorted_by(|one, other| one < other));
    for (part, text) in names.iter().zip(&texts) {
        assert_eq!(text.parse(), Ok(*part));
        assert_eq!(format!("{part:?}"), *text);
        if *part != PartName::WITHOUT_ID {
            assert_eq!(PartName::of_key(&id("pt", text)), *part);
        }
    }
    for text in [
        "", "0", "__", "_0", "0_", "il", "0u", "A0", "0 ", "000", "\u{e9}", "drivers",
    ] {
        assert_eq!(text.parse::<PartName>(), Err(NotAPartName), "{text:?}");
    }
}

/// The texts and the digests stand here as another program gives them: `printf '%s' '<the text>' | sha256sum`.
#[test]
fn the_digests_are_those_of_exactly_these_texts() {
    let [one, other] = [id("gt", "9z"), id("gt", "a0")];
    let scope = id("st", "01");
    let access = cut(&json!({
        "role": { "operator": { "rights": ["read", "write"] } },
        "grant": {
            &other: { "scope": &scope, "right": "read" },
            &one: { "role": "operator", "ends_utc_us": 1.0e6 },
        },
    }));
    let [nine, a] = [
        "1759be926e97b5697957cc8506388f942bd39fc36abc5502e886653186d62fdb",
        "6f3208f5505c7c27af8380c587f7c2d49b01ddc0e22955a41c4fef4f02a0d949",
    ];
    let parts = [
        (
            "9z",
            format!(r#"{{"grant":{{"{one}":{{"ends_utc_us":1000000,"role":"operator"}}}}}}"#),
            nine,
        ),
        (
            "_",
            r#"{"role":{"operator":{"rights":["read","write"]}}}"#.to_owned(),
            ROLES,
        ),
        (
            "a0",
            format!(r#"{{"grant":{{"{other}":{{"right":"read","scope":"{scope}"}}}}}}"#),
            a,
        ),
    ];
    let parts = parts.map(|(name, text, digest)| (name.to_owned(), text, digest.to_owned()));
    assert_eq!(shown_of(&access), parts);
    let list = access.list();
    let text = format!(r#"{{"9z":"{nine}","_":"{ROLES}","a0":"{a}"}}"#);
    assert_eq!(list.text(), text);
    let digest = "85e038fd5a0d77f68dcfc9b2482b0ee2811b60c41b73b85ba2d08c1eb1ea0c57";
    assert_eq!(list.digest().to_string(), digest);
}

/// Two kinds of record can be found by the same key, as a rule and something about it are by names.
#[test]
fn two_kinds_of_record_with_one_key_are_both_in_its_part() {
    let key = id("eq", "3k");
    let both = json!({ "point": { &key: { "name": "Fan" } }, "owner": { &key: { "of": 1 } } });
    let text =
        format!(r#"{{"owner":{{"{key}":{{"of":1}}}},"point":{{"{key}":{{"name":"Fan"}}}}}}"#);
    let digest = "7fd8bc97509cdcb0b89a50d9ca160f7cb9594d5d00be74bbb1be96c8d50edd28";
    let part = ("3k".to_owned(), text, digest.to_owned());
    assert_eq!(shown_of(&cut(&both)), [part]);
}

#[test]
fn a_section_can_have_no_part_or_one_or_only_that_of_the_records_without_an_id() {
    let nothing = cut(&json!({}));
    assert!(nothing.parts().is_empty());
    assert_eq!(nothing.list().text(), "{}");
    assert_eq!(nothing.list().digest().to_string(), NOTHING);

    // Two records of two kinds, with ids that end alike.
    let [point, device] = [id("pt", "3k"), id("dv", "3k")];
    let one =
        json!({ "point": { &point: { "name": "Fan" } }, "device": { &device: { "name": "AHU" } } });
    let one = cut(&one);
    let text = format!(
        r#"{{"device":{{"{device}":{{"name":"AHU"}}}},"point":{{"{point}":{{"name":"Fan"}}}}}}"#
    );
    assert_eq!(shown_of(&one), [("3k".to_owned(), text, FAN.to_owned())]);
    let digest = "16a98cc40431efa21103384db16c258e790d789529b01566c9139589a4e50eb7";
    assert_eq!(one.list().digest().to_string(), digest);

    let role = cut(&json!({ "role": { "operator": { "rights": ["read", "write"] } } }));
    assert_eq!(role.list().text(), format!(r#"{{"_":"{ROLES}"}}"#));
}

#[test]
fn what_a_revision_changed_says_the_new_digest_of_a_part_or_that_it_is_empty_now() {
    let digest = |text: &str| Some(text.parse().unwrap());
    let mut rows = vec![
        (Section::Drivers, name("7q"), None),
        (Section::Access, name("_"), digest(ROLES)),
        (Section::Drivers, name("3k"), digest(FAN)),
        (Section::Access, name("9z"), None),
    ];
    let text =
        format!(r#"{{"access":{{"9z":null,"_":"{ROLES}"}},"drivers":{{"3k":"{FAN}","7q":null}}}}"#);
    let digest = "2d83809ce0dc4cb6119336cdaf56e4e21962b5ca8a90fd5128af947f632eab94";
    for _ in 0..rows.len() {
        rows.rotate_left(1);
        let changed = ChangedParts::of_rows(rows.clone()).unwrap();
        assert_eq!(changed.text(), text);
        assert_eq!(changed.digest().to_string(), digest);
    }
    let nothing = ChangedParts::of_rows([]).unwrap();
    assert_eq!(nothing.text(), "{}");
    assert_eq!(nothing.digest().to_string(), NOTHING);
}

/// A part that the revision emptied has no digest, and never that of `{}`.
#[test]
fn a_revision_changed_each_part_once_and_none_into_nothing() {
    let [fan, nothing] = [FAN, NOTHING].map(|text| text.parse().unwrap());
    let [part, other] = ["3k", "_"].map(name);
    let [here, there] = [Section::Drivers, Section::Access];
    // One name in two sections is two parts.
    let good = [(there, part, Some(fan)), (here, part, None)];
    assert!(ChangedParts::of_rows(good).is_ok());
    let twice = PartRefused::Twice { part };
    let of_nothing = PartRefused::OfNothing { part: other };
    for (row, refused) in [
        ((here, part, Some(fan)), twice),
        ((here, part, None), twice),
        ((here, other, Some(nothing)), of_nothing),
    ] {
        let refused = ChangeRefused {
            section: here,
            part: refused,
        };
        let rows = good.into_iter().chain([row]);
        assert_eq!(ChangedParts::of_rows(rows), Err(refused), "{row:?}");
    }
}

/// As for a list: the row after the last name of the last section is the last that is looked at.
#[test]
fn a_revision_can_have_changed_every_part_there_is_and_not_one_row_more() {
    let parts = || {
        Section::ALL
            .into_iter()
            .flat_map(|it| names().into_iter().map(move |part| (it, part, None)))
    };
    let most = Section::ALL.len() * MOST_PARTS;
    assert!(ChangedParts::of_rows(parts()).is_ok());
    let mut asked = 0;
    let rows = parts().chain(parts()).inspect(|_| asked += 1);
    let refused = ChangeRefused {
        section: Section::ALL[0],
        part: PartRefused::Twice { part: name("00") },
    };
    assert_eq!(ChangedParts::of_rows(rows), Err(refused));
    assert_eq!(asked, most + 1);
}

/// The order is that of the scheme, which is not that of the bytes for these two keys.
#[test]
fn a_part_escapes_and_orders_its_keys_as_a_document_does() {
    let roles = json!({ "role": { "\u{fb33}": {}, "\u{1f600}": {}, "a\"\\\n": {} } });
    let text = "{\"role\":{\"a\\\"\\\\\\n\":{},\"\u{1f600}\":{},\"\u{fb33}\":{}}}";
    let parts = shown_of(&cut(&roles));
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].1, text);
}

#[test]
fn what_is_not_made_of_rows_or_has_no_canonical_form_is_not_cut() {
    for no_rows in [
        json!([]),
        json!("grant"),
        json!({ "grant": [] }),
        json!({ "grant": {} }),
        json!({ "grant": { "gt_1": "publish" } }),
        json!({ "grant": { "gt_1": {} }, "role": {} }),
    ] {
        let refused = SectionParts::cut(&no_rows);
        assert_eq!(refused, Err(DocumentRefused::NotRows), "{no_rows}");
    }
    // The document, its record, the row and the list are four values.
    let row = |items| json!({ "role": { "r": { "rights": vec![0; items] } } });
    assert!(SectionParts::cut(&row(MAX_VALUES - 4)).is_ok());
    for (document, reason) in [
        (json!({ "role": { "r": { "rights": null } } }), Reason::Null),
        (row(MAX_VALUES - 3), Reason::TooManyValues),
    ] {
        let refused = Refused { reason, at: None };
        assert_eq!(canonical::write(&document), Err(refused));
        assert_eq!(SectionParts::cut(&document), Err(refused.into()));
    }
}

/// No part is near a bound here. Each has a document, a record and a row of its own, which count too.
#[test]
fn the_parts_of_a_section_have_the_bounds_of_one_document_together() {
    let of = |values: [Value; 3]| {
        let keys = ["3k", "7q", "zz"].map(|end| id("gt", end));
        let rows = keys.into_iter().zip(values.map(|it| json!({ "is": it })));
        json!({ "grant": Value::Object(rows.collect()) })
    };
    let many = |items| json!(vec![0; items]);
    let long = |bytes| json!("x".repeat(bytes));
    let (items, bytes) = (MAX_VALUES / 3, MAX_BYTES / 3);
    let without = shown_of(&cut(&of([0; 3].map(long))));
    let beside: usize = without.iter().map(|(_, text, _)| text.len()).sum();
    for (reason, last, first) in [
        (
            Reason::TooManyValues,
            of([many(items), many(items), many(MAX_VALUES - 2 * items - 12)]),
            of([many(items), many(items), many(MAX_VALUES - 2 * items - 11)]),
        ),
        (
            Reason::TooLong,
            of([
                long(bytes),
                long(bytes),
                long(MAX_BYTES - 2 * bytes - beside),
            ]),
            of([
                long(bytes),
                long(bytes),
                long(MAX_BYTES - 2 * bytes - beside + 1),
            ]),
        ),
    ] {
        assert_eq!(cut(&last).parts().len(), 3);
        let refused = Refused { reason, at: None };
        assert_eq!(SectionParts::cut(&first), Err(refused.into()));
        // As one document it would fit.
        assert!(canonical::write(&first).is_ok());
    }
}

#[test]
fn a_list_has_each_part_once_and_none_of_nothing() {
    let [fan, roles, nothing] = [FAN, ROLES, NOTHING].map(|text| text.parse().unwrap());
    let [part, other] = ["3k", "_"].map(name);
    let good = [(other, roles), (part, fan)];
    let list = PartList::of_rows(good).unwrap();
    assert_eq!(list.text(), format!(r#"{{"3k":"{FAN}","_":"{ROLES}"}}"#));
    assert_eq!(PartList::of_rows([]), Ok(PartList::default()));
    for (rows, refused) in [
        (vec![good[1], good[0], good[1]], PartRefused::Twice { part }),
        // Also with another digest, of which one would be lost.
        (vec![good[1], (part, roles)], PartRefused::Twice { part }),
        (vec![(part, nothing)], PartRefused::OfNothing { part }),
        (
            vec![good[1], (other, nothing)],
            PartRefused::OfNothing { part: other },
        ),
    ] {
        assert_eq!(PartList::of_rows(rows), Err(refused));
    }
}

/// However many rows there are, the one after the last name is the last that is looked at.
#[test]
fn a_list_takes_every_part_there_is_and_not_one_row_more() {
    let digest: Digest = FAN.parse().unwrap();
    let rows = || names().repeat(2).into_iter().map(|name| (name, digest));
    let all = PartList::of_rows(rows().take(MOST_PARTS)).unwrap();
    assert_eq!(all.digests().len(), 1025);
    let text = all.text();
    let read = canonical::read(&text).unwrap();
    assert_eq!(canonical::write(&read), Ok(text));
    let backwards: Vec<_> = rows().take(MOST_PARTS).collect();
    assert_eq!(PartList::of_rows(backwards.into_iter().rev()), Ok(all));

    let mut asked = 0;
    let refused = PartList::of_rows(rows().inspect(|_| asked += 1));
    assert_eq!(refused, Err(PartRefused::Twice { part: name("00") }));
    assert_eq!(asked, 1026);
}

#[test]
fn a_refusal_says_which_part_it_is_and_what_is_wrong_with_it() {
    let part = name("3k");
    let twice = PartRefused::Twice { part };
    assert_eq!(twice.to_string(), "the part 3k is there twice");
    let refused = ChangeRefused {
        section: Section::Drivers,
        part: PartRefused::OfNothing { part },
    };
    let said = "in the section drivers, the part 3k has the digest of nothing";
    assert_eq!(refused.to_string(), said);
}

/// The rows of a section, by the name of their record and by their key.
type Rows = BTreeMap<(&'static str, String), i64>;

fn any_id() -> impl Strategy<Value = String> {
    let kind = select(EntityKind::ALL);
    (kind, 0..1_u64 << 48, any::<[u8; 10]>()).prop_map(|(kind, at, random)| {
        let at = UNIX_EPOCH + Duration::from_millis(at);
        EntityId::mint(kind, at, random).unwrap().to_string()
    })
}

/// Ids that end in few ways, so that parts have more than one record, and others, and names.
fn any_key() -> impl Strategy<Value = String> {
    prop_oneof![
        select(vec!["3k", "7q", "a0"])
            .prop_flat_map(|end| { any_id().prop_map(move |id| format!("{}{end}", &id[..27])) }),
        any_id(),
        (any_id(), "[a-z/]{0,4}").prop_map(|(id, rest)| format!("{id}/{rest}")),
        "\\PC{1,6}",
    ]
}

fn any_rows() -> impl Strategy<Value = Rows> {
    let record = select(vec!["device", "point", "role"]);
    btree_map((record, any_key()), 0..1000_i64, 0..40)
}

/// The document with these rows, which are put in one after the other.
fn document<'a>(rows: impl IntoIterator<Item = (&'a (&'static str, String), &'a i64)>) -> Value {
    let mut document = json!({});
    for ((record, key), number) in rows {
        document[*record][key] = json!({ "number": number });
    }
    document
}

/// The parts of which the two lists say something else.
fn different(one: &PartList, other: &PartList) -> Vec<PartName> {
    let (one, other) = (one.digests(), other.digests());
    let names = names().into_iter();
    names.filter(|it| one.get(it) != other.get(it)).collect()
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn a_key_is_in_the_part_of_its_first_id_whatever_stands_behind_it(
        id in any_id(), behind in any::<String>(),
    ) {
        let part = PartName::of_key(&id);
        prop_assert_eq!(part.to_string(), &id[27..]);
        prop_assert_eq!(PartName::of_key(&format!("{id}/{behind}")), part);
    }

    #[test]
    fn the_parts_are_the_section_whatever_order_it_came_in(
        (rows, shuffled) in any_rows().prop_flat_map(|rows| {
            let order: Vec<_> = rows.clone().into_iter().collect();
            (Just(rows), Just(order).prop_shuffle())
        }),
    ) {
        let parts = cut(&document(&rows));
        let other = cut(&document(shuffled.iter().map(|(row, number)| (row, number))));
        prop_assert_eq!(&parts, &other);
        let list = parts.list();
        prop_assert_eq!(list.digest(), other.list().digest());
        // No part of a section that was cut is one that a list refuses.
        let digests = list.digests().iter().rev().map(|(name, digest)| (*name, *digest));
        prop_assert_eq!(PartList::of_rows(digests), Ok(list.clone()));
        let mut found = Rows::new();
        for (name, part) in parts.parts() {
            let document = canonical::read(part.text()).unwrap();
            prop_assert_eq!(canonical::write(&document), Ok(part.text().to_owned()));
            prop_assert_eq!(Digest::of(part.text().as_bytes()), part.digest());
            let before = found.len();
            for (record, rows) in object(&document).unwrap() {
                let record = ["device", "point", "role"].into_iter().find(|it| it == record);
                for (key, row) in object(rows).unwrap() {
                    prop_assert_eq!(PartName::of_key(key), *name);
                    found.insert((record.unwrap(), key.clone()), row["number"].as_i64().unwrap());
                }
            }
            prop_assert!(found.len() > before, "the part {} is empty", name);
        }
        prop_assert_eq!(found, rows);
    }

    #[test]
    fn a_change_of_one_record_changes_its_part_and_no_other(
        rows in any_rows(), new in any_key(), at in any::<Index>(),
    ) {
        prop_assume!(!rows.is_empty());
        let list = |rows: &Rows| cut(&document(rows)).list();
        let before = list(&rows);
        let row = rows.keys().nth(at.index(rows.len())).unwrap().clone();
        let part = PartName::of_key(&row.1);

        let mut edited = rows.clone();
        edited.insert(row.clone(), -1);
        let mut added = rows.clone();
        added.insert(("grant", new.clone()), 0);
        let mut removed = rows;
        removed.remove(&row);
        for (after, part) in [
            (list(&edited), part),
            (list(&added), PartName::of_key(&new)),
            (list(&removed), part),
        ] {
            prop_assert_eq!(different(&before, &after), [part]);
            prop_assert_ne!(before.digest(), after.digest());
        }
        // The last record of a part takes the part along.
        let is_left = removed.keys().any(|(_, key)| PartName::of_key(key) == part);
        prop_assert_eq!(list(&removed).digests().contains_key(&part), is_left);
    }
}
