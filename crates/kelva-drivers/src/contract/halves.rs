//! The three halves of a driver, and its task.

use std::error::Error;
use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use kelva_base::clock::MonotonicTime;
use kelva_base::id::{ClaimId, DeviceId, PointId};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::address::PointSource;
use super::exchange::{Cause, ExchangeId, ExchangePage, Principal};
use super::health::{CollectionState, NetworkHealth};
use super::inventory::{FoundDevice, Inventory, ScanScope};
use super::sample::{ProtocolError, Sample, Value};
use super::updates::{DownReason, Updates};

/// What a half gives for a call that waits for a device.
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A driver that was started: its three halves and its task.
///
/// Take it apart at once and give each half to its one holder.
pub struct Driver {
    /// For the point service.
    pub read: Arc<dyn ReadHalf>,
    /// For command authority alone. There is one, and it cannot be copied.
    pub write: Box<dyn WriteHalf>,
    /// For the API, under the right to look for faults.
    pub diagnose: Arc<dyn DiagnoseHalf>,
    /// For whoever runs the node's tasks. The driver runs for as long as this is kept.
    pub task: DriverTask,
}

impl fmt::Debug for Driver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Driver").finish_non_exhaustive()
    }
}

/// The running task of a driver. Dropping it stops the driver without waiting for it.
///
/// A driver that stops marks every point that it collects down, with the reason
/// [`DriverStopped`](super::DownReason::DriverStopped), and ends every stream. Every call that was made
/// of it ends with [`CallError::NotRunning`], also one whose caller keeps it and does not ask for the
/// result, so the link is free for another driver.
#[derive(Debug)]
pub struct DriverTask {
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

impl DriverTask {
    /// A task that ends by itself soon after `stop` is sent or dropped.
    pub(crate) const fn new(stop: oneshot::Sender<()>, task: JoinHandle<()>) -> Self {
        Self {
            stop: Some(stop),
            task,
        }
    }

    /// Stops the driver and waits until it has let go of its link.
    pub async fn stop(mut self) {
        self.stop.take();
        // A task that panicked has ended too, and there is nothing left to stop.
        let _ = (&mut self.task).await;
    }
}

impl Drop for DriverTask {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The half that finds and reads. It changes nothing on any device.
///
/// Any of its calls may find that another device answers in the place of the one configured. The driver
/// then takes every point of the device down at once, as after a regular read. The other way round only
/// a regular read counts, and only one that began after that: an answer of the right device to one of
/// these calls goes to the caller and does not end the state [`Replaced`](super::DeviceState::Replaced).
pub trait ReadHalf: Send + Sync {
    /// Looks for devices in `scope` and sends nothing outside of it. Devices that do not answer are
    /// not in the result, and no result proves that a device is not there.
    ///
    /// An answer from the address of a configured device under another identity is taken for its
    /// replacement as soon as it comes. Nothing proves who sent it. If it was not so, the next regular
    /// read ends it.
    fn scan(
        &self,
        scope: ScanScope,
        cause: Cause,
    ) -> Pending<'_, Result<Vec<FoundDevice>, CallError>>;

    /// Lists what one device offers, with each problem beside the thing it concerns. A device that
    /// falls silent on the way, and a list that takes too long, leave what was read before and the
    /// reason. Which device answers is asked once, at the beginning.
    fn inventory(
        &self,
        device: DeviceId,
        cause: Cause,
    ) -> Pending<'_, Result<Inventory, CallError>>;

    /// Starts to collect `points`, all of them or none. Their values come on the stream, the first
    /// as soon as the device answers. Drop the stream to end their collection.
    ///
    /// The driver may fail and start again, or not have started yet: the points stay watched.
    ///
    /// # Errors
    ///
    /// [`WatchRefused`] for the first point that cannot be collected.
    fn watch(&self, points: Vec<PointSource>) -> Result<Updates, WatchRefused>;

    /// Stops to collect `points`. Nothing more comes for them, also not what was on its way. A point
    /// that is not watched is passed over.
    fn unwatch(&self, points: &[PointId]);

    /// Reads watched points once, now, beside their regular collection. The samples go to the caller
    /// and not to the stream, in the order asked. One request without an answer fails the call, and so
    /// does another device that answers any part of it.
    ///
    /// A device that is lost is not asked: the driver asks it now and then itself, and more requests
    /// would only hold that up. For the same reason the calls of one cause wait for each other.
    fn read_now(
        &self,
        points: &[PointId],
        cause: Cause,
    ) -> Pending<'_, Result<Vec<Sample>, CallError>>;

    /// How the network and its devices are. It asks no device.
    fn health(&self) -> NetworkHealth;

    /// How a point is collected, or `None` when it is not watched. It asks no device.
    fn collection(&self, point: PointId) -> Option<CollectionState>;
}

/// The half that changes a device. Command authority holds it and nothing else does.
///
/// No write of anybody, and no release of one, goes to a device while another one answers in its place:
/// what was approved for the one could move something else on the other. [`may_write`] tells.
///
/// No driver offers to write yet: the calls are here so that their holder is settled from the start.
///
/// [`may_write`]: Self::may_write
pub trait WriteHalf: Send + Sync {
    /// Whether something may be written to `device` now.
    ///
    /// This is the one question that counts before every write and every release of one, whoever asked
    /// for it. The state in the [health](super::DeviceHealth::state) is for people to read. The right
    /// to write needs a point that is collected now and that the configured device answered for, with no
    /// more than the usual few misses since. So it is refused while none of its points is collected,
    /// however their collection ended, and then until a new answer. It is refused as soon as any call
    /// finds another device at the address, and until the configured one answers a regular read itself
    /// that began after that.
    ///
    /// It asks no device. **A yes is as old as the last regular read**, which can be a day, and the
    /// device may have been replaced since. [`apply`](Self::apply) and [`release`](Self::release)
    /// therefore have to look for themselves.
    ///
    /// # Errors
    ///
    /// [`WriteBlocked`]. Nothing may be sent then.
    fn may_write(&self, device: DeviceId) -> Result<(), WriteBlocked>;

    /// Writes one approved value and reads it back. A write that times out is never sent again.
    ///
    /// A driver that offers it asks the device who it is right before the write, and does not write to
    /// another one. [`may_write`](Self::may_write) alone is not enough.
    fn apply(&self, order: WriteOrder) -> Pending<'_, Result<WriteOutcome, NotOffered>>;

    /// Ends one write, if the device still holds what the node wrote, and reads back. It asks the device
    /// who it is first, as [`apply`](Self::apply) does.
    fn release(&self, order: ReleaseOrder) -> Pending<'_, Result<WriteOutcome, NotOffered>>;

    /// Reads who holds the point now: the value of every level of the device that is in use.
    fn inspect(&self, point: PointId) -> Pending<'_, Result<Vec<(u8, Value)>, NotOffered>>;
}

/// The half that helps to find a fault. It never writes to a device.
pub trait DiagnoseHalf: Send + Sync {
    /// The exchange log: up to `at_most` records that follow `after`, or the oldest that are left
    /// when it is `None`. It asks no device.
    fn exchanges(&self, after: Option<ExchangeId>, at_most: usize) -> ExchangePage;

    /// Runs one of the driver's tools by its name.
    ///
    /// # Errors
    ///
    /// [`NotOffered`] always, for now: no driver has a tool yet.
    fn run_tool(
        &self,
        tool: &str,
        principal: Principal,
    ) -> Pending<'_, Result<ToolReport, NotOffered>>;

    /// Starts to copy the frames of the network.
    ///
    /// # Errors
    ///
    /// [`NotOffered`] always, for now: no driver has a tap yet.
    fn tap(&self, principal: Principal) -> Result<FrameTap, NotOffered>;
}

/// What a tool found. No driver has a tool yet, so there is no value of this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolReport {}

/// The frames of a network as they pass. No driver has a tap yet, so there is no value of this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameTap {}

/// One approved write.
#[derive(Clone, Debug, PartialEq)]
pub struct WriteOrder {
    /// The claim that it carries out.
    pub claim: ClaimId,
    /// The point to write.
    pub point: PointId,
    /// The value, in the device's own unit.
    pub value: Value,
    /// The device's level to write at, such as a BACnet priority. `None` for a device without.
    pub level: Option<u8>,
    /// When it must be done. After that it is not sent any more.
    pub deadline: MonotonicTime,
}

/// The end of one write.
#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseOrder {
    /// The claim that ends.
    pub claim: ClaimId,
    /// The point that was written.
    pub point: PointId,
    /// The value that the node wrote. Another one at the level is not the node's and stays.
    pub written: Value,
    /// The device's level that it was written at.
    pub level: Option<u8>,
}

/// What came of a write or of its release.
#[derive(Clone, Debug, PartialEq)]
pub enum WriteOutcome {
    /// It is done, and this was read back.
    Applied(Sample),
    /// It is done, but a stronger level of the device decides the value. This was read back.
    Shadowed(Sample),
    /// The device refused.
    Refused(ProtocolError),
    /// It is not known whether it was done: no answer came, and none to the read after it. That is
    /// not the same as failed.
    Unknown,
}

/// A call that this driver does not offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NotOffered {
    /// The name of the call.
    pub call: &'static str,
}

impl fmt::Display for NotOffered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "this driver does not offer the call \"{}\"", self.call)
    }
}

impl Error for NotOffered {}

/// Why a call gave nothing. Its text is the driver's own and quotes no device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    /// The driver has no link: it starts, waits to start again, or was stopped. Nothing was sent, unless
    /// it was stopped while the call was under way.
    NotRunning,
    /// The network has no such device. Nothing was sent.
    UnknownDevice(DeviceId),
    /// The point is not watched, so the driver does not know where it is. Nothing was sent.
    NotWatched(PointId),
    /// The scope names no device that could exist. Nothing was sent.
    InvalidScope,
    /// The device is lost, for this reason, and the driver asks by itself whether it is back. Nothing
    /// was sent.
    DeviceLost(DownReason),
    /// The device did not answer in time.
    NoAnswer,
    /// A router on the way refused, or the node knows no way to the device.
    NoRoute,
    /// The device turned the request down.
    Refused(ProtocolError),
    /// An answer came that cannot be read, or that does not say which device gave it.
    Unreadable,
    /// Another device answers at the address.
    WrongDevice,
    /// The node's own link failed.
    LinkFailed,
    /// The call took longer than the driver lets it take.
    TookTooLong,
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => f.write_str("the driver is not running"),
            Self::UnknownDevice(device) => write!(f, "the network has no device {device}"),
            Self::NotWatched(point) => write!(f, "the point {point} is not watched"),
            Self::InvalidScope => f.write_str("no device can be in the scope of the scan"),
            Self::DeviceLost(reason) => write!(f, "the device was not asked: {reason}"),
            Self::NoAnswer => f.write_str("the device did not answer"),
            Self::NoRoute => f.write_str("there is no route to the device"),
            Self::Refused(error) => write!(f, "the device refused: {error}"),
            Self::Unreadable => f.write_str("the device gave an answer that cannot be read"),
            Self::WrongDevice => f.write_str("another device answers at the device's address"),
            Self::LinkFailed => f.write_str("the network link failed"),
            Self::TookTooLong => f.write_str("the time for the call was over"),
        }
    }
}

impl Error for CallError {}

/// Why nothing may be written to a device now. Its text is the driver's own and quotes no device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WriteBlocked {
    /// The network has no such device.
    UnknownDevice(DeviceId),
    /// Another device answered at the device's address, and the one configured has not answered since.
    Replaced,
    /// The driver has no link now: it starts, waits to start again, or was stopped.
    NotRunning,
    /// The device is lost for this reason. Who answers at its address when it is back is not known.
    DeviceLost(DownReason),
    /// The device has not answered for any of the points that are collected now, since their collection
    /// began or the driver's task last started. So it is not known which one is at its address. It is
    /// the same when none is collected.
    NotConfirmed,
}

impl fmt::Display for WriteBlocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownDevice(device) => write!(f, "the network has no device {device}"),
            Self::Replaced => f.write_str("another device was found at the device's address"),
            Self::NotRunning => f.write_str("the driver is not running"),
            Self::DeviceLost(reason) => write!(f, "the device is lost: {reason}"),
            Self::NotConfirmed => {
                f.write_str("the device has not answered for a point that is collected now")
            }
        }
    }
}

impl Error for WriteBlocked {}

/// Why points cannot be watched. None of those in the call are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchRefused {
    /// The network has no such device.
    UnknownDevice(DeviceId),
    /// The address of this point is not one that the driver can read.
    InvalidAddress(PointId),
    /// This point is watched already, or is named twice.
    AlreadyWatched(PointId),
    /// The driver was stopped.
    Stopped,
}

impl fmt::Display for WatchRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownDevice(device) => write!(f, "the network has no device {device}"),
            Self::InvalidAddress(point) => {
                write!(f, "the driver cannot read the address of the point {point}")
            }
            Self::AlreadyWatched(point) => write!(f, "the point {point} is watched already"),
            Self::Stopped => f.write_str("the driver was stopped"),
        }
    }
}

impl Error for WatchRefused {}
