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

/// How they are spread.
pub(crate) fn shown(mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;
    let [smallest, median, most, largest] = [0, 50, 90, 100].map(|percent| {
        let at = (times.len() - 1) * percent / 100;
        ms(times[at])
    });
    format!(
        "{} times: smallest {smallest:.1} ms, median {median:.1} ms, 90 % within {most:.1} ms, largest {largest:.1} ms",
        times.len()
    )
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
