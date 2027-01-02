//! A command path that nobody runs, for the tests that command nothing and for those in which no answer comes.

use std::time::Duration;

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, Clock};
use kelva_base::id::{DeviceId, PointId};
use kelva_base::store::Store;
use kelva_base::supervision::{Calls, Heartbeat};
use kelva_drivers::contract::{
    Levels, NotSent, Pending, ReleaseOrder, Report, StationAddress, Value, WriteBlocked, WriteHalf,
    WriteOrder, WritePlace,
};
use kelva_points::command::{Boot, CommandPath, CommandSettings, Commands, LevelTable};

use super::Folder;

/// The run of the boot clock that every test begins in.
pub fn boot() -> BootId {
    BootId::new("first").unwrap()
}

/// Opens a path on the node's file that may write nothing.
pub fn path(folder: &Folder, clock: Clock) -> (CommandPath, Commands) {
    let settings = CommandSettings {
        table: LevelTable::shipped(),
        allowed: Vec::new(),
        boot: Boot {
            id: boot(),
            clock: SimulatedTrust::untrusted().trust(),
        },
    };
    let store = Store::open(&folder.file()).unwrap();
    let device = Box::new(Nowhere);
    let opened = CommandPath::open(settings, device, &store, clock, Heartbeat::default());
    let (path, commands) = opened.unwrap();
    (path, Commands::clone(&commands))
}

/// The write half of a driver that reaches no device.
struct Nowhere;

impl WriteHalf for Nowhere {
    fn may_write(&self, _: DeviceId) -> Result<(), WriteBlocked> {
        Err(WriteBlocked::NotRunning)
    }

    fn may_release(&self, _: &WritePlace) -> Result<(), WriteBlocked> {
        Err(WriteBlocked::NotRunning)
    }

    fn losses(&self, _: DeviceId) -> u64 {
        0
    }

    fn in_flight(&self) -> Duration {
        Duration::ZERO
    }

    fn calls(&self) -> Calls {
        Calls::default()
    }

    fn place_of(&self, _: PointId) -> Result<WritePlace, NotSent> {
        Err(NotSent::NotOffered)
    }

    fn place_named(&self, _: &str) -> Result<WritePlace, NotSent> {
        Err(NotSent::NotOffered)
    }

    fn address_of(&self, _: DeviceId) -> Option<StationAddress> {
        None
    }

    fn as_sent(&self, _: PointId, _: &Value) -> Result<Value, NotSent> {
        Err(NotSent::NotOffered)
    }

    fn apply(&self, _: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        Box::pin(async { Err(NotSent::NotOffered) })
    }

    fn release(&self, _: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        Box::pin(async { Err(NotSent::NotOffered) })
    }

    fn inspect(&self, _: WritePlace) -> Pending<'static, Result<Levels, NotSent>> {
        Box::pin(async { Err(NotSent::NotOffered) })
    }
}
