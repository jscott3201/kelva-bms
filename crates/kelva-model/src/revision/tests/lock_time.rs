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

use std::time::Duration;

use rusqlite::TransactionBehavior;

use super::*;

/// How many publications are measured for each size.
const PUBLICATIONS: u32 = 100;

/// What a driver knows of `points` points, after `edits` changes.
fn drivers(points: u32, edits: u32) -> SectionDocument {
    let rows = (0..points).map(|number| {
        let edit = if number == edits { "renamed" } else { "temperature" };
        let row = json!({
            "name": format!("AHU-{} supply air {edit} {number}", number / 40),
            "device": format!("dv_{:026}", number / 40),
            "address": { "object": "analog-input", "instance": number, "property": "present-value" },
            "poll_class": "normal",
            "range": [-40, 121.5],
            "stale_after_ms": 90_000,
            "unit": "DEG_C",
            "enabled": true,
        });
        (format!("pt_{number:026}"), row)
    });
    content(
        Section::Drivers,
        &json!({ "point": Value::Object(rows.collect()) }),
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

fn shown(mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    let (median, largest) = (times[times.len() / 2], times[times.len() - 1]);
    format!("median {:.1} ms, largest {:.1} ms", ms(median), ms(largest))
}

/// Publishes one change of `points` points after another, and prints how long each held the lock.
fn measure(points: u32, touches_model: bool, writes_out: bool) {
    let clock = Clock::system();
    let since = |start: Moment| {
        let now = clock.now().monotonic();
        now.checked_duration_since(start.monotonic()).unwrap()
    };
    let folder = Folder::new();
    let mut writer = writer(&folder);
    let first = [drivers(points, points), model(points, points)];
    publish_on(&mut writer, None, &first).unwrap();
    let bytes = first.each_ref().map(|document| document.text().len());
    let other = Connection::open(folder.file()).unwrap();
    // Outside of a transaction: inside of one these change nothing.
    for (name, value) in [
        ("synchronous", 2),
        ("fullfsync", 1),
        ("checkpoint_fullfsync", 1),
    ] {
        other.pragma_update(None, name, value).unwrap();
        let set = other.pragma_query_value(None, name, |row| row.get::<_, i64>(0));
        assert_eq!(set, Ok(value), "{name}");
    }

    let (mut held, mut made) = (Vec::new(), Vec::new());
    for edit in 0..PUBLICATIONS {
        let start = clock.now();
        let mut sections = vec![drivers(points, edit)];
        if touches_model {
            sections.push(model(points, edit));
        }
        made.push(since(start));
        let checked_by = build();
        let publication = Publication {
            base: Some(u64::from(edit) + 1),
            at: clock.now(),
            publisher: "J. Meyer",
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
    println!(
        "{points} points, {} of {bytes:?} bytes, {}, {PUBLICATIONS} publications: lock {}; before the lock {}; \
         reading the head {:?}",
        if touches_model { "both" } else { "the first" },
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
        for touches_model in [false, true] {
            for writes_out in [false, true] {
                measure(points, touches_model, writes_out);
            }
        }
    }
}
