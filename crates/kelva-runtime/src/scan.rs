//! The thread that runs an instance.
//!
//! It waits until a frame is due, runs it and hands the record to the sink. It never waits for a
//! device, a disk or whoever takes the records. Everything that decides something is in
//! [`Instance::step`].

use std::error::Error;
use std::fmt;
use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::supervision::Heartbeat;
use kelva_points::table::LatestValues;

use crate::instance::Instance;
use crate::sink::FrameSink;

/// The longest wait before the clock is read again. The operating system's timers need not count the
/// time in which the machine was suspended, and the node's clock does. So after a suspend a frame is at
/// most this much later than it has to be.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// A thread that runs one instance until it is stopped.
///
/// Dropping this tells the thread to stop and does not wait for it. The sink is dropped with the thread,
/// so the receiver of a [`frame_queue`](crate::sink::frame_queue) finds its queue closed, also when the
/// thread died.
#[derive(Debug)]
pub struct ScanThread {
    /// Nothing is ever sent. The thread stops when this is dropped.
    stop: Sender<()>,
    thread: JoinHandle<()>,
}

impl ScanThread {
    /// Starts a thread that runs `instance` on the values of `latest` and gives every record to `sink`.
    ///
    /// `clock` is the clock that `latest` judges ages with, and that the instance was started at. The thread marks
    /// `heartbeat` before each wait, which is a second at most.
    ///
    /// # Errors
    ///
    /// When the operating system cannot start a thread.
    pub fn start(
        instance: Instance,
        latest: LatestValues,
        clock: Clock,
        sink: impl FrameSink + 'static,
        heartbeat: Heartbeat,
    ) -> io::Result<Self> {
        let (stop, stopped) = channel();
        let thread = thread::Builder::new()
            .name("kelva-scan".to_owned())
            .spawn(move || {
                scan(instance, &latest, &clock, sink, |wait| {
                    heartbeat.mark();
                    goes_on(&stopped, wait)
                })
            })?;
        Ok(Self { stop, thread })
    }

    /// Whether the thread has ended. Before [`stop`](Self::stop) was called, that means that it died.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.thread.is_finished()
    }

    /// Stops the thread and waits for it. A frame that is running is finished and delivered first.
    ///
    /// # Errors
    ///
    /// [`ScanThreadDied`] when the thread had died of a panic.
    pub fn stop(self) -> Result<(), ScanThreadDied> {
        drop(self.stop);
        self.thread.join().map_err(|_| ScanThreadDied)
    }
}

/// The scan thread died of a panic, and no frame ran after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanThreadDied;

impl fmt::Display for ScanThreadDied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the scan thread died of a panic")
    }
}

impl Error for ScanThreadDied {}

/// Waits. False when the thread is to stop.
fn goes_on(stopped: &Receiver<()>, wait: Duration) -> bool {
    stopped.recv_timeout(wait) == Err(RecvTimeoutError::Timeout)
}

/// Runs `instance` until `wait` says to stop. `wait` is given how long to wait for at most.
fn scan(
    mut instance: Instance,
    latest: &LatestValues,
    clock: &Clock,
    mut sink: impl FrameSink,
    mut wait: impl FnMut(Duration) -> bool,
) {
    loop {
        if let Some(frame) = instance.step(|| clock.now(), latest) {
            sink.deliver(frame);
        }
        // `None` is a frame that came due while the last one ran.
        let until_due = instance
            .next_due()
            .checked_duration_since(clock.now().monotonic())
            .unwrap_or_default();
        if !wait(until_due.min(LONGEST_WAIT)) {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
