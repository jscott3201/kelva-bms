//! The stream: what is there now, and then every change.
//!
//! Nothing is queued for a reader. Once a second the points and the rules are read and the event store is
//! asked for the number of its newest event: [`news`]. Each stream is a [`session`] that remembers what it
//! sent last, and compares that with the news when its reader has taken the last message. So:
//!
//! - a reader that is a little slow gets the newest state of a point and not every state on the way;
//! - events are read from the store by their number, so none is left out however slow the reader is;
//! - a slow reader costs the node one message, and is sent away when it does not take it.
//!
//! # Where a reader goes on
//!
//! Every event has an [id](crate::event_id), and so has each snapshot: that of the last event before it. A
//! client that comes back gives the last id it got. It gets the events after it first and the snapshot then,
//! so that at no point in between has it got an id that is ahead of an event it has not seen.

pub(crate) mod message;
pub(crate) mod news;
pub(crate) mod session;
