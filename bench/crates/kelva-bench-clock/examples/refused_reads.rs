//! Reads of a clock that the gate has to refuse in the node, and one that it lets pass.
//!
//! It shows that the check refuses anything at all: the gate runs it over this file, and wants one error for each of
//! the first three and none for the last (`.agents/gate.sh`, `docs/testing.md`, "Clock reads"). The ordinary lints
//! accept the file, since the bench may read any clock.

use std::time::Instant;

fn without_an_exception() -> Instant {
    Instant::now()
}

#[allow(clippy::disallowed_methods, reason = "it is no `expect`")]
fn with_an_allow() -> Instant {
    Instant::now()
}

#[expect(clippy::disallowed_methods)]
fn with_an_exception_that_says_no_reason() -> Instant {
    Instant::now()
}

#[expect(clippy::disallowed_methods, reason = "the form that passes")]
fn with_an_exception() -> Instant {
    Instant::now()
}

fn main() {
    let reads = [
        without_an_exception(),
        with_an_allow(),
        with_an_exception_that_says_no_reason(),
        with_an_exception(),
    ];
    println!("{reads:?}");
}
