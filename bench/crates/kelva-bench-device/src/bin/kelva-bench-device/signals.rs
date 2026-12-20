//! The signals that stop the device: Ctrl+C (SIGINT) and SIGTERM. They work as they do for the
//! node: the first asks for a stop, and a second one ends the program at once.

use std::io;
use std::process;
use std::time::Duration;

use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};

use crate::output::Printer;

/// A signal within this time of the first counts as the same one: a terminal can send one to each
/// program it runs, and a person can press Ctrl+C twice at once.
const ONE_SIGNAL: Duration = Duration::from_secs(1);

/// How long the program waits at most for its last complaint, when a second signal ends it.
const LAST_COMPLAINT: Duration = Duration::from_millis(500);

/// The exit code when a second signal ends the program.
const ENDED_AT_ONCE: i32 = 1;

/// Ctrl+C and SIGTERM, caught. Once they are, neither ends the program by itself.
pub struct Signals {
    interrupt: Signal,
    terminate: Signal,
}

impl Signals {
    /// Catches both.
    ///
    /// # Errors
    ///
    /// When the system refuses to give one of them to the program.
    pub fn catch() -> io::Result<Self> {
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    /// Waits for the next of them.
    async fn next(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
    }
}

/// Follows the signals for as long as the program runs. The first one sets `ask`, which asks for a
/// stop. The next one after [`ONE_SIGNAL`] ends the program at once with 1, whatever the stop is
/// doing: a stop that waits for something that never comes, such as an output that nobody reads.
pub async fn follow(mut signals: Signals, ask: watch::Sender<bool>, printer: Printer) {
    signals.next().await;
    let until = Instant::now() + ONE_SIGNAL;
    ask.send_replace(true);
    while timeout_at(until, signals.next()).await.is_ok() {}
    signals.next().await;
    printer.complain("told to stop a second time, so the program ends now");
    printer
        .finish_complaints(Instant::now() + LAST_COMPLAINT)
        .await;
    process::exit(ENDED_AT_ONCE);
}
