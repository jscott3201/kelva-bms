//! How long a publication keeps everybody else from writing to the node store.
//!
//! This measures and checks nothing: a busy machine would fail any bound. So no test run has it, and its figure
//! goes into the data and service patterns note by hand. On a quiet machine, with nothing else running:
//!
//! ```text
//! cargo test --release -p kelva-model --lib lock_time -- --ignored --nocapture
//! ```
//!
//! The time runs from when the transaction has the lock until the change is on the disk. The files are in the
//! temporary folder, so point `TMPDIR` to the disk that is to be measured.
//!
//! On macOS a change is stored when the drive has it in its own cache, which a loss of power empties. So there is
//! also a run on a connection of its own that has the drive write it out. On Linux both do that.

use rusqlite::TransactionBehavior;

use super::*;
use crate::canonical;
use crate::document::tests::of_parts;
use crate::tests::lock_time::{shown, since, writing_out};

/// How many publications are measured for each size.
const PUBLICATIONS: u32 = 50;

/// What a driver knows of the point with this number, after `edits` changes.
fn in_a_driver(number: u32, edits: u32) -> Value {
    let edit = if number == edits {
        "renamed"
    } else {
        "temperature"
    };
    json!({
        "name": format!("AHU-{} supply air {edit} {number}", number / 40),
        "device": format!("dv_{:026}", number / 40),
        "address": { "object": "analog-input", "instance": number, "property": "present-value" },
        "poll_class": "normal",
        "range": [-40, 121.5],
        "stale_after_ms": 90_000,
        "unit": "DEG_C",
        "enabled": true,
    })
}

fn drivers(points: u32, edits: u32) -> SectionDocument {
    let rows = (0..points).map(|number| (format!("pt_{number:026}"), in_a_driver(number, edits)));
    content(
        Section::Drivers,
        &json!({ "point": Value::Object(rows.collect()) }),
    )
}

/// More points than a section can be made of today, in every part that an id can lead to.
fn past_the_bound(points: u32, edits: u32) -> SectionDocument {
    let parts: Vec<_> = (0..1024_u32)
        .map(|part| {
            let name = two_letters(part as usize);
            let rows = (part..points).step_by(1024).map(|number| {
                let row = canonical::write(&in_a_driver(number, edits)).unwrap();
                format!("\"pt_{:024}{name}\":{row}", number / 1024)
            });
            let rows = rows.collect::<Vec<_>>().join(",");
            let text = format!("{{\"point\":{{{rows}}}}}");
            (name, text)
        })
        .collect();
    of_parts(
        Section::Drivers,
        parts.iter().map(|(name, text)| (&name[..], text.clone())),
    )
}

/// What the same points mean.
fn model(points: u32, edits: u32) -> SectionDocument {
    let rows = (0..points).map(|number| {
        let class = if number == edits { "Return" } else { "Supply" };
        let row = json!({
            "class": format!("{class}_Air_Temperature_Sensor"),
            "owner": format!("eq_{:026}", number / 40),
            "source": "naming rule",
            "basis": "the name ends in SAT and the unit is a temperature",
            "tags": { "floor": (number / 400).to_string() },
        });
        (format!("pt_{number:026}"), row)
    });
    let document = json!({ "point_meaning": Value::Object(rows.collect()) });
    SectionDocument::of(declared::RECORDS, Section::Model, &document).unwrap()
}

/// Publishes what this says before the first change, and then after one change more each time. It prints how long each held
/// the lock.
fn measure(what: &str, says: &dyn Fn(u32) -> Vec<SectionDocument>, writes_out: bool) {
    let clock = Clock::system();
    let since = |start| since(&clock, start);
    let folder = Folder::new();
    let mut writer = writer(&folder);
    let first = says(u32::MAX);
    publish_on(&mut writer, None, &first).unwrap();
    let bytes: Vec<_> = first.iter().map(|document| document.length()).collect();
    let other = writing_out(&folder.file());

    let (mut held, mut made) = (Vec::new(), Vec::new());
    for edit in 0..PUBLICATIONS {
        let start = clock.now();
        let sections = says(edit);
        let base = writer.read(Base::read).unwrap();
        made.push(since(start));
        let checked_by = build();
        let publication = Publication {
            base: &base,
            at_utc_us: micros(clock.now().civil()),
            publisher: &Personal::new("J. Meyer".to_owned()),
            summary: "One point renamed",
            checked_by: &checked_by,
            sections: &sections,
        };
        let mut locked = clock.now();
        if writes_out {
            let change =
                Transaction::new_unchecked(&other, TransactionBehavior::Immediate).unwrap();
            locked = clock.now();
            publish(&change, &publication).unwrap();
            change.commit().unwrap();
        } else {
            let digests = writer.change(|change| {
                locked = clock.now();
                publish(change, &publication)
            });
            assert!(digests.is_ok());
        }
        held.push(since(locked));
    }
    let start = clock.now();
    assert!(head_of(&mut writer).unwrap().is_some());
    let head = since(start);
    let start = clock.now();
    read_of(&mut writer, 1).unwrap();
    println!(
        "{what} of {bytes:?} bytes, {}, {PUBLICATIONS} publications: lock {}; before the lock {}; reading the head {head:?}, \
         and the first revision {:?}",
        if writes_out {
            "out of the drive's cache"
        } else {
            "as the node stores"
        },
        shown(held),
        shown(made),
        since(start),
    );
}

#[test]
#[ignore = "it measures and checks nothing"]
fn lock_time_of_a_publication() {
    for points in [5_000, 10_000] {
        for writes_out in [false, true] {
            let what = format!("{points} points");
            measure(&what, &|edits| vec![drivers(points, edits)], writes_out);
            let both = |edits| vec![drivers(points, edits), model(points, edits)];
            measure(&format!("{what} and what they mean"), &both, writes_out);
        }
    }
}

#[test]
#[ignore = "it measures and checks nothing"]
fn lock_time_beside_a_hundred_thousand_points() {
    let says = |edits| vec![past_the_bound(100_000, edits)];
    measure("100,000 points", &says, false);
}
