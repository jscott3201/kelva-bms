//! The driver contract, revision 1.
//!
//! One driver runs one network: one way to reach devices, such as a BACnet/IP port. It starts once
//! and gives a [`Driver`], whose halves are separate values for separate holders:
//!
//! | Half | Holder | What it does |
//! | --- | --- | --- |
//! | [`ReadHalf`] | the point service | finds devices and points, collects values, tells its health |
//! | [`WriteHalf`] | command authority alone | changes a device |
//! | [`DiagnoseHalf`] | the API, under a right | the exchange log, tools; never a write |
//!
//! Nothing leads from one half to another. Who holds the read half cannot write:
//!
//! ```compile_fail,E0599
//! use kelva_drivers::contract::{ReadHalf, WriteOrder};
//!
//! fn write(read: &dyn ReadHalf, order: WriteOrder) {
//!     let _ = read.apply(order);
//! }
//! ```
//!
//! # What a driver says of a value
//!
//! A [`Sample`] is what the device said and nothing more: the value in the device's own unit, or why
//! there is none, the flags the device set, and the [`Moment`](kelva_base::clock::Moment) at which
//! the answer arrived. A driver converts nothing, judges no range and never fills in a value it did
//! not read. Silence is not a sample: it is a [`Down`], for every point of a device that is lost, or
//! for one point alone that a device never answers for.
//!
//! # A device in the place of another
//!
//! A driver finds out whether the device that answers is the one that was configured, where the
//! protocol lets it. If it is another one, every point goes down at once with
//! [`DownReason::Replaced`], the [health](DeviceHealth::last_replacement) names both, and no write of
//! anybody goes there. It does not matter which call found it. It ends when the configured device
//! answers a regular read again, and for no other reason: not when the other one falls silent, and not
//! when the driver opens its link anew. There is no call yet by which a person confirms the new device.
//! Whether a write may go is asked with [`WriteHalf::may_write`], and of nothing else. The driver has
//! that from its regular reads, so whatever writes asks the device who it is once more.
//!
//! # Every request has a cause
//!
//! Whoever asks says why, with a [`Cause`]: collection, command authority, or a person or program
//! that looks for a fault. The driver charges the cost to that cause and writes it in the
//! [`Exchange`] records: one for the call, and one for each request of it.

mod address;
mod command;
mod exchange;
mod halves;
mod health;
mod inventory;
mod sample;
mod updates;

pub use address::{DeviceIdentity, PointAddress, PointSource, StationAddress};
pub use command::{
    Levels, NotSent, ReleaseOrder, Report, WriteAnswer, WriteBlocked, WriteHalf, WriteOrder,
    WritePlace,
};
pub use exchange::{
    Asker, CallId, Cause, Covers, Exchange, ExchangeId, ExchangePage, Operation, Origin, Outcome,
    Principal, RawText, Service, Wire,
};
pub(crate) use exchange::{Ended, ExchangeLog};
pub use halves::{
    CallError, DiagnoseHalf, Driver, DriverTask, FrameTap, NotOffered, Pending, ReadHalf,
    ToolReport, WatchRefused,
};
pub use health::{
    Collected, CollectionState, DeviceHealth, DeviceState, Failure, FailureKind, HealthCopy,
    LastError, NetworkHealth, NetworkState, Reason, Replacement, Spent, Usage,
};
pub use inventory::{
    DeviceFacts, FoundDevice, FoundPoint, Inventory, PropertyProblem, ScanScope, UnreadObject,
};
pub use sample::{
    BacnetError, DeviceText, DeviceUnit, Flags, ProtocolError, ReadProblem, Sample, Value, Via,
};
pub use updates::{Down, DownReason, Update, UpdateSink, Updates};

/// The revision of this contract. It changes in place and stays 1 until the node's 1.0.
pub const REVISION: u32 = 1;
