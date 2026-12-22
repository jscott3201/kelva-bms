//! How long the largest call keeps everybody else from writing to the node store.
//!
//! This measures and checks nothing: a busy machine would fail any bound. So no test run has it. On a quiet machine,
//! with nothing else running:
//!
//! ```text
//! cargo test --release -p kelva-model --lib draft::tests::lock_time -- --ignored --nocapture --test-threads=1
//! ```
//!
//! The time runs from when the transaction has the lock until the change is on the disk. The files are in the
//! temporary folder, so point `TMPDIR` to the disk that is to be measured. On macOS there is also a run in which the
//! drive writes its own cache out, as for the revisions.

use kelva_base::clock::Clock;
use rusqlite::TransactionBehavior;

use super::*;
use crate::tests::lock_time::{shown, since, writing_out};

/// How many calls are measured for each shape.
const CALLS: u8 = 50;

/// What a call is full of.
struct Shape {
    what: &'static str,
    count: usize,
    /// The bytes of each key, each reason and each row.
    key: usize,
    reason: usize,
    row: usize,
}

/// Each has as much as one call may have: of changes, of bytes, or of both.
const SHAPES: [Shape; 5] = [
    Shape {
        what: "new points",
        count: LARGEST_CALL / (29 + 300),
        key: 29,
        reason: 0,
        row: 300,
    },
    Shape {
        what: "many small rows",
        count: MOST_IN_A_CALL,
        key: 29,
        reason: 0,
        row: LARGEST_CALL / MOST_IN_A_CALL - 29,
    },
    Shape {
        what: "the longest keys",
        count: LARGEST_CALL / (LONGEST_TEXT + 12),
        key: LONGEST_TEXT,
        reason: 0,
        row: 12,
    },
    Shape {
        what: "the longest keys and reasons",
        count: LARGEST_CALL / (LONGEST_TEXT + LONGEST_REASON + 12),
        key: LONGEST_TEXT,
        reason: LONGEST_REASON,
        row: 12,
    },
    Shape {
        what: "the longest rows",
        count: 3,
        key: 29,
        reason: 0,
        row: LONGEST_ROW,
    },
];

/// Adds as many changes of a shape to a draft as fit into a call, again and again. Prints how long each call held the
/// lock.
fn measure(shape: &Shape, writes_out: bool) {
    let clock = Clock::system();
    let since = |start| since(&clock, start);
    let mut site = Site::new();
    let other = writing_out(&site.folder.file());
    let mut by = site.by();
    // The longest that somebody can be, which is in each change as well.
    let name = Name::new(&"\"".repeat(256)).unwrap();
    by.actor.who = Who::Person { id: id(9), name };
    let row = named(&"n".repeat(shape.row - 11));
    let reason = "r".repeat(shape.reason);
    let (mut held, mut made) = (Vec::new(), Vec::new());
    let mut draft = site.open(1);
    for call in 1..=CALLS {
        let first = usize::from(call) * MOST_IN_A_CALL;
        // The numbers come in no order, as ids do that were minted over time.
        let keys = (first..first + shape.count).map(|at| {
            let number = at.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            format!("{number:0width$}", width = shape.key)
        });
        let keys: Vec<_> = keys.collect();
        let changes = keys.iter().map(|key| RowChange {
            reason: (shape.reason > 0).then_some(&*reason),
            ..point(key, Some(&row))
        });
        let changes: Vec<_> = changes.collect();
        let start = clock.now();
        let step = site.writer.read(|moment| {
            let (declared, source) = (declared::RECORDS, Source::Workspace);
            add_of(declared, moment, draft, Some(1), &changes, source, &by)
        });
        let step = step.unwrap();
        made.push(since(start));
        let mut locked = clock.now();
        if writes_out {
            let change =
                Transaction::new_unchecked(&other, TransactionBehavior::Immediate).unwrap();
            locked = clock.now();
            draft = step.store(&change).unwrap();
            change.commit().unwrap();
        } else {
            let stored = site.writer.change(|change| {
                locked = clock.now();
                step.store(change)
            });
            draft = stored.unwrap();
        }
        held.push(since(locked));
    }
    println!(
        "{}, {} changes, {}: lock {}; before the lock {}",
        shape.what,
        shape.count,
        if writes_out {
            "out of the drive's cache"
        } else {
            "as the node stores"
        },
        shown(held),
        shown(made),
    );
}

#[test]
#[ignore = "it measures and checks nothing"]
fn lock_time_of_a_call() {
    for shape in &SHAPES {
        for writes_out in [false, true] {
            measure(shape, writes_out);
        }
    }
}

/// How long it takes to look through the largest draft, as each step and each page of it does before anything else.
#[test]
#[ignore = "it measures and checks nothing"]
fn time_to_look_through_the_largest_draft() {
    let clock = Clock::system();
    let mut site = Site::new();
    let draft = site.open(1);
    super::bounds::fill(&site, draft, MOST_IN_A_DRAFT, [0, 0, 260]);
    let times = (0..50).map(|_| {
        let start = clock.now();
        let size = site.writer.read(|moment| table::size(moment, draft.id));
        assert_eq!(size.unwrap().0, MOST_IN_A_DRAFT);
        since(&clock, start)
    });
    println!("{MOST_IN_A_DRAFT} changes: {}", shown(times.collect()));
}
