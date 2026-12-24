//! The bounds of the API. Everything a caller can make the node hold or wait for ends at one of them.
//!
//! They are for all callers together, and keep the rest of the node safe from the API. They do not keep callers
//! safe from each other: without sign-in nobody can tell one from another. A program on this machine can keep
//! others out
//!
//! - of the streams, with as many slow ones as there may be. One lasts as long as it takes a message within
//!   [`slow_reader`](Limits::slow_reader).
//! - of everything, with as many requests as there may be connections, each for a long page that it takes
//!   slowly. One lasts for [`request_time`](Limits::request_time), and the program can ask again. This is the one
//!   thing that keeps a release out.
//! - of commands, with as many as the node takes in a minute. Commands that wait hold few connections, so releasing
//!   and reading go on.
//!
//! That is accepted for version 0.1, which is for the simulator. Shares and rates for each caller come with
//! sign-in.

use std::num::{NonZeroU32, NonZeroUsize};
use std::time::Duration;

/// How many entries a page has when the caller does not say.
pub(crate) const PAGE: NonZeroUsize = NonZeroUsize::MIN.saturating_add(99);

/// The most entries a page can have.
pub(crate) const LONGEST_PAGE: usize = 500;

/// How many commands the node takes in a minute when nobody has set another number.
///
/// A person at a screen does not come near it. The ledger keeps a row of about a kilobyte for each, for good, so a
/// program that asks without end makes 50 MB a day at most.
pub const COMMANDS_PER_MINUTE: NonZeroU32 = NonZeroU32::MIN.saturating_add(29);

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
    /// How much longer than that a connection has when it does not come back to its worker, before the log says so.
    pub(crate) late_time: Duration,
    /// How many connections are open at once. Each one takes a file handle from the rest of the node.
    pub(crate) connections: usize,
    /// How long one question to the event store may take, with the wait for its turn. It is longer than
    /// the five seconds after which SQLite itself says that the file is busy. A store that hangs counts as
    /// readable until then, which is a [`tick`](Self::tick) longer when it hangs right after a question.
    pub(crate) store_time: Duration,
    /// How long a command waits until the one before it is done.
    pub(crate) turn_time: Duration,
    /// How many commands wait for that at once. Each holds one of the `connections`, so it is far below that number.
    pub(crate) waiting_commands: usize,
    /// How long a caller waits for what came of its change. The change goes on after that, and nobody knows yet
    /// how it ends. It is twice as long as a driver may take for one write. With the times for the head and the body,
    /// and for the turn of a command or a look at the ledger after a release, it is shorter than
    /// [`request_time`](Self::request_time), so every caller gets its answer.
    pub(crate) change_time: Duration,
    /// How many streams are open at once.
    pub(crate) streams: usize,
    /// The most points that a stream carries.
    pub(crate) stream_points: usize,
    /// How often the points and the rules are read for the streams, and the event store asked for news.
    pub(crate) tick: Duration,
    /// How long a stream goes on after the last reading of the points. Without another one nothing that it
    /// said is known to hold, so it ends.
    pub(crate) silent_after: Duration,
    /// How long a stream waits until its reader has taken the last message.
    pub(crate) slow_reader: Duration,
    /// How often a stream says that all it said still holds.
    pub(crate) heartbeat: Duration,
    /// How long the requests that run may take to end when the node stops.
    pub(crate) stop_time: Duration,
    /// How long the listener may do nothing but fail before serving ends with the error.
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
            late_time: Duration::from_secs(5),
            connections: 128,
            store_time: Duration::from_secs(8),
            turn_time: Duration::from_secs(5),
            waiting_commands: 8,
            change_time: Duration::from_secs(30),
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
