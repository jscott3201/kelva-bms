//! How long the largest call keeps everybody else from writing to the node store.
//!
//! This measures and checks nothing: a busy machine would fail any bound. So no test run has it. On a quiet machine,
//! with nothing else running:
//!
//! ```text
//! cargo test --release -p kelva-model --lib lock_time_of_a_call -- --ignored --nocapture
//! ```
//!
//! The time runs from when the transaction has the lock until the change is on the disk. The files are in the
//! temporary folder, so point `TMPDIR` to the disk that is to be measured. On macOS there is also a run in which the
//! drive writes its own cache out, as for the revisions.

use kelva_base::clock::Clock;
use rusqlite::TransactionBehavior;

use super::*;
use crate::tests::lock_time::{shown, since, writing_out};

/// How many calls are measured for each size.
const CALLS: u8 = 50;

/// Adds a thousand changes to a draft, each with a row of about `bytes` bytes, and the same to another draft, and so
/// on. Prints how long each call held the lock.
fn measure(bytes: usize, writes_out: bool) {
    let clock = Clock::system();
    let since = |start| since(&clock, start);
    let mut site = Site::new();
    let other = writing_out(&site.folder.file());
    let row = named(&"n".repeat(bytes));
    let (mut held, mut made) = (Vec::new(), Vec::new());
    for call in 1..=CALLS {
        let draft = site.open(call);
        let first = usize::from(call) * MOST_IN_A_CALL;
        let keys = (first..first + MOST_IN_A_CALL).map(|at| format!("pt_{at:026}"));
        let keys: Vec<_> = keys.collect();
        let changes: Vec<_> = keys.iter().map(|key| point(key, Some(&row))).collect();
        let start = clock.now();
        let step = site.prepared(draft, &changes).unwrap();
        made.push(since(start));
        let mut locked = clock.now();
        if writes_out {
            let change =
                Transaction::new_unchecked(&other, TransactionBehavior::Immediate).unwrap();
            locked = clock.now();
            step.store(&change).unwrap();
            change.commit().unwrap();
        } else {
            let stored = site.writer.change(|change| {
                locked = clock.now();
                step.store(change)
            });
            assert!(stored.is_ok());
        }
        held.push(since(locked));
    }
    println!(
        "{MOST_IN_A_CALL} changes with rows of {bytes} bytes, {}, {CALLS} calls: lock {}; before the lock {}",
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
    // A point of today, and what fills a mebibyte.
    for bytes in [300, 1_000] {
        for writes_out in [false, true] {
            measure(bytes, writes_out);
        }
    }
}
