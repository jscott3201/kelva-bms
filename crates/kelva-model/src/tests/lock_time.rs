//! What the measurements of how long a change holds the lock of the node store have in common.

use std::path::Path;
use std::time::Duration;

use kelva_base::clock::{Clock, Moment};
use rusqlite::Connection;

/// How long ago `start` was.
pub(crate) fn since(clock: &Clock, start: Moment) -> Duration {
    let now = clock.now().monotonic();
    now.checked_duration_since(start.monotonic()).unwrap()
}

/// The median and the largest of them.
pub(crate) fn shown(mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    let (median, largest) = (times[times.len() / 2], times[times.len() - 1]);
    format!("median {:.1} ms, largest {:.1} ms", ms(median), ms(largest))
}

/// A connection that has the drive write out its own cache with each change.
pub(crate) fn writing_out(file: &Path) -> Connection {
    let other = Connection::open(file).unwrap();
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
    other
}
