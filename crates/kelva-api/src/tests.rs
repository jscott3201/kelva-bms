//! The whole API, asked as a client asks it: with the bytes of a request, over a connection in memory on the
//! paused clock or over loopback.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod body;
mod bounds;
mod commands;
mod document;
mod door;
mod events;
mod following;
mod footprint;
mod guide;
mod kept_workers;
mod listening;
mod points;
mod schema;
mod serving;
mod stated_unit;
pub(crate) mod support;
