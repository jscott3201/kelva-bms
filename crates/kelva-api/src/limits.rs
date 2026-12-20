//! The bounds of the API. Everything a caller can make the node hold or wait for ends at one of them.

use std::num::NonZeroUsize;
use std::time::Duration;

/// How many entries a page has when the caller does not say.
pub(crate) const PAGE: NonZeroUsize = NonZeroUsize::MIN.saturating_add(99);

/// The most entries a page can have.
pub(crate) const LONGEST_PAGE: usize = 500;

/// The bounds that a test makes smaller. The node runs with the [default](Self::default) ones.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// The most bytes of a request's target, header names and header values together.
    pub(crate) head_bytes: usize,
    /// The most header lines of a request.
    pub(crate) head_fields: usize,
    /// The most bytes of a request's body.
    pub(crate) body_bytes: usize,
    /// How long a connection may take to send the head of its request. It is closed without an answer
    /// then, because there is no request to answer.
    pub(crate) head_time: Duration,
    /// How long a request may take to send its body.
    pub(crate) body_time: Duration,
    /// How long a connection may take nothing of what is sent to it. It is cut then.
    pub(crate) write_time: Duration,
    /// How long a connection may last in all, unless a stream runs on it. It is cut then: a client that takes
    /// a few bytes now and then would hold it for good.
    pub(crate) request_time: Duration,
    /// How many connections are open at once. Each one takes a file handle from the rest of the node.
    pub(crate) connections: usize,
    /// How long one question to the event store may take, with the wait for its turn. It is longer than
    /// the five seconds after which SQLite itself says that the file is busy.
    pub(crate) store_time: Duration,
    /// How many streams are open at once.
    pub(crate) streams: usize,
    /// The most points that a stream carries.
    pub(crate) stream_points: usize,
    /// How often the points and the rules are read for the streams, and the event store asked for news.
    pub(crate) tick: Duration,
    /// How old a reading of the points may be when a stream begins with it, and how long a stream waits
    /// for the next one. Without one nothing that it said is known to hold, so it ends.
    pub(crate) silent_after: Duration,
    /// How long a stream waits until its reader has taken the last message.
    pub(crate) slow_reader: Duration,
    /// How often a stream says that all it said still holds.
    pub(crate) heartbeat: Duration,
    /// How long the requests that run may take to end when the node stops.
    pub(crate) stop_time: Duration,
    /// How long the listener may fail without a break before serving ends with the error.
    pub(crate) accept_time: Duration,
}

/// The most bytes and header lines that are read at all. Between the limit above and this one the caller
/// gets a problem document, and past it a bare status: hyper refuses the head before there is a request.
pub(crate) const MOST_HEAD_BYTES: usize = 64 * 1024;
pub(crate) const MOST_HEAD_FIELDS: usize = 256;

impl Default for Limits {
    fn default() -> Self {
        Self {
            head_bytes: 16 * 1024,
            head_fields: 64,
            body_bytes: 64 * 1024,
            head_time: Duration::from_secs(10),
            body_time: Duration::from_secs(10),
            write_time: Duration::from_secs(20),
            request_time: Duration::from_secs(60),
            connections: 128,
            store_time: Duration::from_secs(8),
            streams: 8,
            stream_points: 2000,
            tick: Duration::from_secs(1),
            silent_after: Duration::from_secs(5),
            slow_reader: Duration::from_secs(10),
            heartbeat: Duration::from_secs(15),
            stop_time: Duration::from_secs(5),
            accept_time: Duration::from_secs(30),
        }
    }
}
