//! The stream: what is there now, and then every change.
//!
//! Nothing is queued for a reader. Once a second the points and the rules are read and the event store is
//! asked for its newest events: [`news`]. An [`inspection`] looks for events that went bad. Each stream is a [`session`] that remembers what it said last, and
//! compares that with the news when its reader has taken the last message. Beside it runs a [`trail`], which
//! gets the events from the store. So:
//!
//! - a reader that is a little slow gets the newest state of a point and not every state on the way;
//! - events are read from the store by their number, so none is left out however slow the reader is;
//! - a store that is slow, hangs or has much to tell holds up no news of a point or a rule;
//! - a slow reader costs the node one message, and is sent away when it does not take it.
//!
//! # Where a reader goes on
//!
//! Every event has an [id](crate::event_id), and a client that comes back gives the last id it got. It gets a
//! snapshot at once and the events after that id then. So an event can be older than what the client knows of
//! its rule, and each one is sent with what the rule says now beside it. A message has an id only when the
//! client has got every event up to that one, or began after it.
//!
//! # What the rule says now is never from before the event
//!
//! All that a stream says of points and rules comes from one row of readings, so nothing that it says goes
//! back in time. An event can be newer than the last reading. Then it waits for the next one, which is a
//! second away at most, and for the events that the desk of the news finds there is one at once. The status of
//! a rule is never behind the store: the recorder notes what a frame says before it stores the event.

pub(crate) mod inspection;
pub(crate) mod message;
pub(crate) mod news;
pub(crate) mod session;
mod trail;
