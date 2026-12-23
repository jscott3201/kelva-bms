//! What it takes to fill the largest drafts. It measures and checks nothing: a busy machine would fail any bound.
//!
//! ```text
//! cargo test --release -p kelva-model --lib filling::measured -- --ignored --nocapture --test-threads=1
//! ```

use super::*;
use crate::plan::tests::size::{point_and_meaning, section};
use crate::tests::lock_time::{shown, since};

/// How many points the head has, each with what it means.
const POINTS: usize = 27_000;

/// Fills a draft that takes all points and meanings away and brings new points up to the most changes that there can be.
/// Somebody else publishes one more point before the first call when the head `moves`.
fn measure(moves: bool) {
    let clock = Clock::system();
    let [row, meaning] = point_and_meaning("AHU-12 supply air temperature 480");
    let head = |points| {
        [
            section(Section::Drivers, "point", points, &row),
            section(Section::Model, "point_meaning", POINTS, &meaning),
        ]
    };
    let mut site = Site::empty();
    publish_on(&mut site.writer, None, &head(POINTS)).unwrap();
    let new = fields(serde_json::from_str(&row).unwrap());
    // The keys that `section` gives to its rows, and others.
    let key = |number| format!("pt_{number:026}");
    let gone = ["point", "point_meaning"].map(|record| (0..POINTS).map(move |it| (record, it)));
    let first = POINTS + 1;
    let more = (first..first + MOST_IN_A_DRAFT - 2 * POINTS).map(|it| ("point", it));
    let rows = gone.into_iter().flatten().chain(more);
    let rows: Vec<_> = rows
        .map(|(record, it)| (record, key(it), it >= first))
        .collect();

    let filler = site.opens_to_fill(1, rows.len()).unwrap();
    if moves {
        publish_on(&mut site.writer, Some(1), &head(first)[..1]).unwrap();
    }
    let (by, start) = (site.by(), clock.now());
    let mut filled = Filled::Partly(filler);
    let (mut before, mut held) = (Vec::new(), Vec::new());
    // As many as fit into a call with their rows.
    for rows in rows.chunks(MOST_IN_A_CALL.min(LARGEST_CALL / (row.len() + 29))) {
        let changes = rows.iter().map(|(record, key, is_new)| RowChange {
            record,
            ..point(key, is_new.then_some(&new))
        });
        let changes: Vec<_> = changes.collect();
        let Filled::Partly(mut filler) = filled else {
            panic!("it is whole too early");
        };
        let writer = &mut site.writer;
        let begun = clock.now();
        let step = writer.read(|moment| filler.prepared(moment, &changes, Source::Node, &by));
        let step = step.unwrap();
        before.push(since(&clock, begun));
        let mut locked = clock.now();
        let stored = writer.change(|change| {
            locked = clock.now();
            filler.stored(change, &step)
        });
        held.push(since(&clock, locked));
        let (at, is_whole) = stored.unwrap();
        filler.at = at;
        filled = if is_whole {
            // What it takes when nobody knows whether the last call is stored. It is a change, so all others wait for it.
            let (looks, why) = (clock.now(), ChangeError::NotKnown(StoreError::Full));
            assert!(filler.after(writer, why, &by).is_ok());
            println!("the look afterwards: {:?}", since(&clock, looks));
            Filled::Whole(at)
        } else {
            Filled::Partly(filler)
        };
    }
    assert!(matches!(filled, Filled::Whole(_)));
    println!(
        "{} changes, the head moves: {moves}: {:?} in all; before the lock {}; lock {}",
        rows.len(),
        since(&clock, start),
        shown(before),
        shown(held)
    );
}

#[test]
#[ignore = "it measures and checks nothing"]
fn time_to_fill_the_largest_draft() {
    for moves in [false, true] {
        measure(moves);
    }
}
