//! The three halves of a driver, and its task.

use std::error::Error;
use std::fmt;
use std::pin::Pin;
use std::sync::Arc;

use kelva_base::id::{DeviceId, PointId};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::address::PointSource;
use super::command::WriteHalf;
use super::exchange::{Cause, ExchangeId, ExchangePage, Principal};
use super::health::{CollectionState, HealthCopy, NetworkHealth};
use super::inventory::{FoundDevice, Inventory, ScanScope};
use super::sample::{ProtocolError, Sample};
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

    /// Lists what one device offers, with each problem beside the thing it concerns. Once the list of its
    /// objects is read, a device that falls silent, a link that ends, and a reading that takes too long, leave
    /// what was read before and the reason. Before that, the call fails. Which device answers is asked once, at
    /// the beginning.
    ///
    /// It is read in parts, and an order to write goes between two of them.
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

    /// How the network and its devices are now. It asks no device.
    ///
    /// This waits for the lock of the driver, which an order that hangs can hold for good. So give it a limit, on a thread
    /// that may wait. It is for the core of the node, where the end of a part or the release of a claim hangs on the answer.
    /// Everybody else takes the [copy](Self::health_copy).
    fn health(&self) -> NetworkHealth;

    /// The same as the driver has left it last. This waits for nothing that the driver does, so an order that hangs in the
    /// driver holds up nobody who reads it. A service reads this and never [`health`](Self::health).
    ///
    /// The driver leaves a copy at once when the state of the network or of a device changes, and every second besides. While
    /// it works, a copy is one or two seconds old at most. It gets older only while the driver hangs, and [`HealthCopy::at`] says
    /// how old. The last one, of a driver that was stopped, says that. What a call has cost that was cut off then is not in it.
    fn health_copy(&self) -> Arc<HealthCopy>;

    /// How a point is collected, or `None` when it is not watched. It asks no device.
    fn collection(&self, point: PointId) -> Option<CollectionState>;

    /// About how many bytes of memory the driver holds now for the points that it collects and for its log of
    /// [exchanges](ExchangePage). It asks no device, and holds up the driver for no longer than [`health`](Self::health).
    ///
    /// What is on its way to or from a device is not in it, and neither are the values that wait in a stream.
    fn memory(&self) -> u64;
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
