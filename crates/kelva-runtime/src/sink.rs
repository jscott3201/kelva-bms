//! Where the records of an instance go.
//!
//! The scan thread hands each record to a [`FrameSink`] and goes on. Behind it is usually the queue of
//! [`frame_queue`], which never makes the scan thread wait: a record that does not fit is dropped and
//! counted. A frame is never run again to deliver it a second time.

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{
    Receiver, RecvError, RecvTimeoutError, SyncSender, TryRecvError, sync_channel,
};
use std::time::Duration;

use crate::frame::Frame;

/// Takes the record of each frame.
pub trait FrameSink: Send {
    /// Takes one record. It is called on the scan thread, so it must not wait for anything: no lock that
    /// is held for long, no disk and no network. What it cannot take it drops, and counts. The sink itself is
    /// dropped there too, when its instance leaves the thread, and that must not wait either.
    fn deliver(&mut self, frame: Frame);
}

/// The sending end of a queue of records.
#[derive(Debug)]
pub struct FrameQueue {
    sender: SyncSender<Frame>,
    status: QueueStatus,
}

/// The receiving end of a queue of records.
///
/// When the sending end is gone, because the scan thread stopped or died, what is still in the queue
/// comes out first, and then each call says that the queue is closed. From then on nothing is known of
/// the rule, so the last answer must not be shown as if it still held.
#[derive(Debug)]
pub struct FrameReceiver {
    receiver: Receiver<Frame>,
    status: QueueStatus,
}

/// What becomes of the records of a queue, for whoever keeps the scan thread.
///
/// The thread takes the sending end with it and tells nobody when its records reach no one, so take
/// this from [`FrameQueue::status`] before it starts. It stays readable when both ends are gone.
#[derive(Clone, Debug, Default)]
pub struct QueueStatus(Arc<Counts>);

#[derive(Debug, Default)]
struct Counts {
    dropped: AtomicU64,
    /// Those of them since the last record that got in.
    dropped_at_end: AtomicU64,
    receiver_is_gone: AtomicBool,
}

impl QueueStatus {
    /// How many records were dropped since the queue was made, because it was full or the receiver was
    /// gone.
    ///
    /// The place of a dropped record shows in the records around it: from one to the next,
    /// [`Frame::due`] moves on by one period and one more for each frame in [`Frame::skipped`], unless a
    /// record between them was dropped.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.0.dropped.load(Ordering::Relaxed)
    }

    /// How many records were dropped since the last one that got into the queue.
    ///
    /// No record comes after them, so nothing in the queue tells of them. Read it when the sending end is
    /// gone and the queue is empty: while the scan thread runs it can be a record behind.
    #[must_use]
    pub fn dropped_at_end(&self) -> u64 {
        self.0.dropped_at_end.load(Ordering::Relaxed)
    }

    /// Whether the receiver is gone. The rule still runs then, and nobody learns what it finds.
    #[must_use]
    pub fn receiver_is_gone(&self) -> bool {
        self.0.receiver_is_gone.load(Ordering::Relaxed)
    }
}

/// Makes a queue that holds at most `capacity` records.
///
/// The memory for all of them is taken here. With a capacity that needs more than there is, this panics
/// or ends the process, so bound a number that comes from a file before it gets here.
#[must_use]
pub fn frame_queue(capacity: NonZeroUsize) -> (FrameQueue, FrameReceiver) {
    let (sender, receiver) = sync_channel(capacity.get());
    let status = QueueStatus::default();
    (
        FrameQueue {
            sender,
            status: status.clone(),
        },
        FrameReceiver { receiver, status },
    )
}

impl FrameQueue {
    /// What becomes of the records of this queue.
    #[must_use]
    pub fn status(&self) -> QueueStatus {
        self.status.clone()
    }
}

impl FrameSink for FrameQueue {
    /// Puts the record in the queue. When the queue is full, or the receiver is gone, the record is
    /// dropped and counted.
    fn deliver(&mut self, frame: Frame) {
        let counts = &self.status.0;
        if self.sender.try_send(frame).is_ok() {
            counts.dropped_at_end.store(0, Ordering::Relaxed);
        } else {
            counts.dropped.fetch_add(1, Ordering::Relaxed);
            counts.dropped_at_end.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Drop for FrameReceiver {
    fn drop(&mut self) {
        let is_gone = &self.status.0.receiver_is_gone;
        is_gone.store(true, Ordering::Relaxed);
    }
}

impl FrameReceiver {
    /// What becomes of the records of this queue. It stays readable when this end has gone to a thread.
    #[must_use]
    pub fn status(&self) -> QueueStatus {
        self.status.clone()
    }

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

    /// How many records were dropped since the queue was made. See [`QueueStatus::dropped`].
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.status.dropped()
    }
}
