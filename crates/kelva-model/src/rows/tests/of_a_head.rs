//! That whoever reads the rows of the head has those that were published there, or none.

use super::*;
use crate::canonical::MAX_BYTES;
use crate::check::{self, Problem};
use crate::draft::tests::Site;
use crate::load::{HEAVIEST_HEAD, HEAVIEST_LOAD, by_itself, weight};
use crate::plan::Rules;
use crate::plan::tests::size::section as many;
use crate::plan::tests::{RULES, grant, gt, pt};
use crate::record::RECORDS;
use crate::revision::section_parts::PartName;
use crate::revision::{Base, Part};

fn records(point: &str) -> Value {
    json!({
        "device": { "dv_1": { "name": "Controller" } },
        "point": { pt(1): { "name": point, "stale_after_ms": 1.5 }, pt(2): { "name": "Pump" } },
        "point_meaning": { pt(1): { "class": "Fan" } },
        "role": { "operator": { "rights": ["read"] } },
        "grant": { gt(1): grant(Some("operator")) },
    })
}

/// These of the records.
fn only(records: &Value, names: &[&str]) -> SiteRows {
    let mut rows = rows_of(records);
    rows.retain(|row, _| names.contains(&&*row.record));
    rows
}

fn read_by(
    rules: Rules,
    writer: &mut Writer,
    sections: &[Section],
) -> Result<HeadRows, HeadNotRead> {
    writer.read(|moment| HeadRows::read_by(&rules, moment, sections))
}

fn read(writer: &mut Writer, sections: &[Section]) -> Result<HeadRows, HeadNotRead> {
    read_by(RULES, writer, sections)
}

/// A site with one revision of these documents, whatever is in them.
fn with(sections: &[SectionDocument]) -> Site {
    let mut site = Site::empty();
    publish_on(&mut site.writer, None, sections).unwrap();
    site
}

#[test]
fn the_rows_are_those_of_the_named_sections_of_the_head_and_come_with_its_digests() {
    let mut site = Site::empty();
    site.head(None, &records("Fan"));
    site.head(Some(1), &records("Blower"));
    let head = site.writer.read(revision::head_record).unwrap().unwrap();
    let all = records("Blower");
    // In whatever order they are named, and however often.
    for (sections, names) in [
        (&[Section::Drivers][..], &["device", "point"][..]),
        (
            &[Section::Access, Section::Drivers, Section::Access],
            &["device", "point", "role", "grant"],
        ),
        (&[Section::Settings], &[]),
        (&[], &[]),
    ] {
        let read = read(&mut site.writer, sections).unwrap();
        assert_eq!(read.digests(), Some(&head.digests));
        assert_eq!(read.rows(), &only(&all, names), "{sections:?}");
    }
    let of_the_node = site
        .writer
        .read(|moment| HeadRows::read(moment, &[Section::Drivers]));
    assert_eq!(
        of_the_node.unwrap().rows(),
        &only(&all, &["device", "point"])
    );
}

#[test]
fn a_site_without_a_revision_has_no_rows_and_that_is_no_error() {
    let read = read(&mut Site::empty().writer, &Section::ALL).unwrap();
    assert_eq!((read.digests(), read.rows()), (None, &SiteRows::new()));
}

/// Something else than what was published is given out for nothing in the world: the parts of the node run on it.
#[test]
fn a_head_or_a_section_that_is_not_as_it_was_published_gives_no_rows() {
    let of_the_point = pt(1)[27..].parse().unwrap();
    let drivers = Part::OfSection(Section::Drivers, of_the_point);
    let document = "UPDATE model_section_part SET document =";
    let of_drivers = "WHERE document LIKE '%Blower%'";
    for (does, part) in [
        (
            format!("{document} replace(document, 'Blower', 'Heater') {of_drivers}"),
            drivers,
        ),
        // That of the revision before.
        (
            format!(
                "{document} (SELECT document FROM model_section_part WHERE document LIKE '%\"Fan\",%') {of_drivers}"
            ),
            drivers,
        ),
        (format!("{document} '{{}}' {of_drivers}"), drivers),
        (
            format!("{document} CAST(x'ff' AS TEXT) {of_drivers}"),
            drivers,
        ),
        (
            format!("DELETE FROM model_section_part {of_drivers}"),
            drivers,
        ),
        (
            "UPDATE model_revision SET (sections, digest) = (SELECT sections, digest FROM model_revision \
             WHERE number = 1) WHERE number = 2"
                .to_owned(),
            Part::Record,
        ),
        (
            "DELETE FROM model_revision WHERE number = 2".to_owned(),
            Part::Row,
        ),
    ] {
        let mut site = Site::empty();
        site.head(None, &records("Fan"));
        site.head(Some(1), &records("Blower"));
        by_hand(
            &site.folder,
            &format!("PRAGMA ignore_check_constraints = ON; {does}"),
        );
        let altered = HeadNotRead::Unreadable(Unreadable::Altered { revision: 2, part });
        for sections in [&[Section::Drivers][..], &Section::ALL] {
            let read = read(&mut site.writer, sections);
            assert_eq!(read, Err(altered.clone()), "{does}");
        }
        // What nobody has asked for keeps nobody from the rest.
        let others = read(&mut site.writer, &[Section::Access, Section::Model]);
        match part {
            Part::OfSection(..) => assert_eq!(others.unwrap().rows().len(), 3, "{does}"),
            _ => assert_eq!(others, Err(altered), "{does}"),
        }
    }
}

/// Each is stored with its right digests, as by somebody who knows how the node makes them.
#[test]
fn a_section_that_has_no_rows_of_records_gives_none() {
    for text in [
        "",
        "[]",
        "null",
        r#"{"point":[]}"#,
        r#"{"point":{"pt_1":"Fan"}}"#,
        r#"{"point":{"pt_1":{"name":null}}}"#,
        r#"{"point":{"pt_1":{},"pt_1":{}}}"#,
        r#"{"point":{"pt_1":{"name":"Fan"}}"#,
    ] {
        let mut site = with(&[of_text(Section::Drivers, text)]);
        let part = Part::OfSection(Section::Drivers, PartName::WITHOUT_ID);
        let revision = 1;
        let altered = HeadNotRead::Unreadable(Unreadable::Altered { revision, part });
        let read = read(&mut site.writer, &[Section::Drivers]);
        assert_eq!(read, Err(altered), "{text}");
    }
}

/// A build that has moved a record to another section reads the head of one that had not.
#[test]
fn a_record_outside_the_section_that_it_is_declared_for_is_refused_by_its_name() {
    let point = |is_in| many(is_in, "point", 1, r#"{"name":"Fan"}"#);
    let right = point(Section::Drivers);
    // It is neither the first nor the last record there.
    let among = r#"{"aaa":{"a":{}},"point":{"pt_1":{"name":"Fan"}},"zzz":{"z":{}}}"#;
    let among = of_text(Section::Settings, among);
    for sections in [
        vec![point(Section::Settings)],
        vec![right.clone(), point(Section::Settings)],
        vec![among.clone()],
        vec![right, among],
    ] {
        let mut site = with(&sections);
        for asked in [&[Section::Settings][..], &Section::ALL] {
            let refused = read(&mut site.writer, asked).unwrap_err();
            let outside = HeadNotRead::OutsideItsSection {
                record: "point",
                is_in: Section::Settings,
                belongs_to: Section::Drivers,
            };
            assert_eq!(refused, outside);
            let says = "the section settings of the site configuration has rows of the record point, which belongs to the \
                 section drivers";
            assert_eq!(refused.to_string(), says);
        }
        let of_drivers = read(&mut site.writer, &[Section::Drivers]).unwrap();
        assert_eq!(of_drivers.rows().len(), sections.len() - 1);
    }
}

/// Also when two sections have it with the same key. One of the two rows is there then, and it is a finding whichever that
/// is: the one that says nothing as well.
#[test]
fn a_record_that_nobody_has_declared_comes_along_and_is_a_finding() {
    let row = |is_in, says: &str| many(is_in, "sensor", 1, says);
    let (empty, named) = ("{}", r#"{"name":"Fan"}"#);
    for [one, other] in [[empty, named], [named, empty], [named, named]] {
        let mut site = with(&[row(Section::Drivers, one), row(Section::Settings, other)]);
        for (sections, says) in [
            (&Section::ALL[..], vec![one, other]),
            (&[Section::Drivers], vec![one]),
            (&[Section::Settings], vec![other]),
        ] {
            let read = read(&mut site.writer, sections).unwrap();
            let rows = read.rows().iter();
            let rows: Vec<_> = rows
                .map(|(row, it)| (&*row.record, json!(it).to_string()))
                .collect();
            let [("sensor", is)] = &rows[..] else {
                panic!("{rows:?}");
            };
            assert!(says.contains(&&**is), "{is}");
            let findings = check::of_rows(read.rows());
            let findings = findings.first().iter();
            let findings = findings.map(|it| (&*it.place.row.record, it.problem));
            assert_eq!(
                findings.collect::<Vec<_>>(),
                [("sensor", Problem::NoSuchRecord)]
            );
        }
    }
}

/// The rows of all sections count together, and also what each has more for standing by itself.
#[test]
fn what_is_read_takes_no_more_memory_than_a_plan_may_and_the_refusal_says_by_how_much() {
    let mut site = Site::empty();
    site.head(None, &records("Fan"));
    let sections = [Section::Drivers, Section::Access];
    let base = site.writer.read(Base::read).unwrap();
    let head = site.writer.read(revision::head).unwrap().unwrap();
    let weight: usize = sections.iter().map(|it| head.document(*it).weight()).sum();
    assert!(weight < base.weight_with(&[]));
    let names = ["device", "point", "point", "role", "grant"];
    let most = weight + names.map(by_itself).iter().sum::<usize>();
    let rules = |heaviest_load| Rules {
        heaviest_load,
        ..RULES
    };
    let read = read_by(rules(most), &mut site.writer, &sections).unwrap();
    assert_eq!((read.rows().len(), read.weight), (5, weight));
    let refused = read_by(rules(most - 1), &mut site.writer, &sections).unwrap_err();
    assert_eq!(refused, HeadNotRead::TooLarge { by: 1 });
    let says = "the site configuration is 0.1 MB larger than a node can read at a time";
    assert_eq!(refused.to_string(), says);
}

/// Whoever builds it first and counts then says that it is altered. All that the section before it takes counts already.
#[test]
fn a_section_that_is_too_large_is_refused_before_anything_is_built_of_it() {
    let first = many(Section::Model, "point_meaning", 1, r#"{"class":"Fan"}"#);
    let no_rows = of_text(Section::Drivers, r#"{"point":[]}"#);
    let most = first.weight() + by_itself("point_meaning") + no_rows.weight();
    let mut site = with(&[first, no_rows]);
    let mut by = |heaviest_load| {
        let rules = Rules {
            heaviest_load,
            ..RULES
        };
        read_by(rules, &mut site.writer, &[Section::Model, Section::Drivers]).unwrap_err()
    };
    assert_eq!(by(most - 1), HeadNotRead::TooLarge { by: 1 });
    let part = Part::OfSection(Section::Drivers, PartName::WITHOUT_ID);
    let revision = 1;
    let altered = HeadNotRead::Unreadable(Unreadable::Altered { revision, part });
    assert_eq!(by(most), altered);
}

/// Somebody has altered the store so that a name of some kilobytes stands once in the text, and would stand in each row.
#[test]
fn the_name_of_a_record_is_counted_for_each_of_its_rows() {
    const ROWS: usize = 10_000;
    let name = "n".repeat(100_000);
    let mut site = with(&[many(Section::Drivers, &name, ROWS, "{}")]);
    let refused = read(&mut site.writer, &[Section::Drivers]).unwrap_err();
    let HeadNotRead::TooLarge { by } = refused else {
        panic!("{refused:?}");
    };
    assert!(by > ROWS * name.len() - HEAVIEST_LOAD, "{by}");
}

/// Or a start would find no way past a head that a node has published.
#[test]
fn every_head_that_can_be_published_can_be_read() {
    // The lightest row of a record that needs a field. One of a record that needs none can say nothing, and a section has
    // room for only so many of those.
    let with_a_field = weight(r#""":{"a":""}"#);
    let bare = MAX_BYTES / r#""pt_00000000000000000000000000":{},"#.len();
    let (needs, bares): (Vec<&Record>, Vec<_>) = RECORDS
        .iter()
        .partition(|record| record.needed().next().is_some());
    assert!(!needs.is_empty() && !bares.is_empty());
    let needs = needs.iter().map(|record| by_itself(record.name));
    let most = HEAVIEST_HEAD / with_a_field * needs.max().unwrap();
    let bares = bares.iter().map(|record| bare * by_itself(record.name));
    let load = HEAVIEST_HEAD + most + bares.sum::<usize>();
    assert!(load <= HEAVIEST_LOAD, "{load}");
}

#[test]
fn the_debug_form_of_the_rows_does_not_show_what_they_say() {
    let mut site = Site::empty();
    site.head(None, &records("Fan"));
    let read = read(&mut site.writer, &Section::ALL).unwrap();
    let shown = format!("{read:?}");
    assert!(shown.contains("rows: 6"), "{shown}");
    assert!(
        !shown.contains("Fan") && !shown.contains("operator"),
        "{shown}"
    );
}
