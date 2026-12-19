//! Where the records of an instance go.
//!
//! The scan thread hands each record to a [`FrameSink`] and goes on. Behind it is usually the queue of
//! [`frame_queue`], which never makes the scan thread wait: a record that does not fit is dropped and
//! counted. A frame is never run again to deliver it a second time.

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{
    Receiver, RecvError, RecvTimeoutError, SyncSender, TryRecvError, sync_channel,
};
use std::time::Duration;

use crate::frame::Frame;

/// Takes the record of each frame.
pub trait FrameSink: Send {
    /// Takes one record. It is called on the scan thread, so it must not wait for anything: no lock that
    /// is held for long, no disk and no network. What it cannot take it drops, and counts.
    fn deliver(&mut self, frame: Frame);
}

/// The sending end of a queue of records.
#[derive(Debug)]
pub struct FrameQueue {
    sender: SyncSender<Frame>,
    dropped: Arc<AtomicU64>,
}

/// The receiving end of a queue of records.
///
/// When the sending end is gone, because the scan thread stopped or died, what is still in the queue
/// comes out first, and then each call says that the queue is closed. From then on nothing is known of
/// the rule, so the last answer must not be shown as if it still held.
#[derive(Debug)]
pub struct FrameReceiver {
    receiver: Receiver<Frame>,
    dropped: Arc<AtomicU64>,
}

/// Makes a queue that holds at most `capacity` records. Its memory is taken here.
#[must_use]
pub fn frame_queue(capacity: NonZeroUsize) -> (FrameQueue, FrameReceiver) {
    let (sender, receiver) = sync_channel(capacity.get());
    let dropped = Arc::new(AtomicU64::new(0));
    (
        FrameQueue {
            sender,
            dropped: Arc::clone(&dropped),
        },
        FrameReceiver { receiver, dropped },
    )
}

impl FrameSink for FrameQueue {
    /// Puts the record in the queue. When the queue is full, or nobody receives any more, the record is
    /// dropped and counted.
    fn deliver(&mut self, frame: Frame) {
        if self.sender.try_send(frame).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl FrameReceiver {
    /// Waits for the next record.
    ///
    /// # Errors
    ///
    /// [`RecvError`] when the queue is closed and empty.
    pub fn recv(&self) -> Result<Frame, RecvError> {
        self.receiver.recv()
    }

    /// Waits for the next record, for at most `timeout`.
    ///
    /// # Errors
    ///
    /// [`RecvTimeoutError`] when none came in that time, or the queue is closed and empty.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<Frame, RecvTimeoutError> {
        self.receiver.recv_timeout(timeout)
    }

    /// The next record, if one is there.
    ///
    /// # Errors
    ///
    /// [`TryRecvError`] when none is there, or the queue is closed and empty.
    pub fn try_recv(&self) -> Result<Frame, TryRecvError> {
        self.receiver.try_recv()
    }

    /// How many records were dropped since the queue was made.
    ///
    /// The place of a dropped record shows in the records around it: from one to the next,
    /// [`Frame::due`] moves on by one period and one more for each frame in [`Frame::skipped`], unless a
    /// record between them was dropped.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}
