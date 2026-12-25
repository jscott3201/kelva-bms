//! About how much memory the API takes.
//!
//! It is an estimate from sizes that were measured, and not a bound from the limits of the API: nothing says how much longer
//! an event is in an answer than in the store.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use kelva_points::table::Reading;

/// The routes, the channels and the handles of one API.
const API: usize = 20 * 1024;

/// What a rule says now, and its last event, which the news of the streams have.
const RULE: usize = 2 * 1024;

/// A connection: its task, and the first buffer of the HTTP library for each direction. It is about a third more while a
/// request waits for its answer.
const CONNECTION: usize = 24 * 1024;

/// Tells how much memory the API takes.
///
/// All clones are one count. Whoever starts the API keeps one and gives a clone to each API that it starts, so it also has
/// what is left of one that was given up.
#[derive(Clone, Debug, Default)]
pub struct ApiFootprint(Arc<AtomicU64>);

impl ApiFootprint {
    /// About how many bytes the API takes now, with every connection that is open. Zero when no API is there.
    ///
    /// It has the bytes of an answer that wait for their caller. Not in it are an answer that is being worked out, a body
    /// that arrives, and an older reading of the points that a stream keeps while its client takes nothing. Nobody waits
    /// for whoever asks.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.0.load(Relaxed)
    }

    /// An API with so many points and rules. The streams hear of them from a reading that it always has.
    pub(crate) fn api(&self, points: usize, rules: usize) -> Taken {
        self.take(API + points * size_of::<Reading>() + rules * RULE)
    }

    pub(crate) fn connection(&self) -> Taken {
        self.take(CONNECTION)
    }

    fn take(&self, bytes: usize) -> Taken {
        let fixed = bytes as u64;
        self.0.fetch_add(fixed, Relaxed);
        Taken {
            all: self.clone(),
            fixed,
            longest: AtomicU64::default(),
        }
    }
}

/// What one holder has in the count, for as long as this is there.
#[derive(Debug)]
pub(crate) struct Taken {
    all: ApiFootprint,
    fixed: u64,
    /// The longest piece that it has [sent](Self::sends).
    longest: AtomicU64,
}

impl Taken {
    /// The connection sends a piece of so many bytes. The HTTP library copies it into a buffer of its own, which grows with
    /// the longest piece and stays so until the connection ends. For a stream it reserves up to twice as much, and never
    /// writes to the rest, so that is not in the count.
    pub(crate) fn sends(&self, bytes: usize) {
        let bytes = bytes as u64;
        let before = self.longest.fetch_max(bytes, Relaxed);
        let more = bytes.saturating_sub(before);
        self.all.0.fetch_add(more, Relaxed);
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        let bytes = self.fixed + *self.longest.get_mut();
        self.all.0.fetch_sub(bytes, Relaxed);
    }
}
