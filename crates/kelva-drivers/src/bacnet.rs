//! The BACnet driver: one network, one device, read by polling.
//!
//! [`start`] opens a BACnet/IP port and gives the driver's halves. [`start_on`] does the same over
//! any other link of the stack, which is how tests run it in memory.
//!
//! # What it sends
//!
//! - At every poll interval it reads the watched points with ReadPropertyMultiple, as many in one
//!   request as fit, and falls back to ReadProperty for a device that does not know the former.
//! - Every read also asks for the device's own identity. Values count only when the device says that
//!   it is the one configured, so a device that was put in the place of another is found out in the
//!   same answer and none of its values is taken for the other's.
//! - A request goes out once. The next regular read is the second try.
//! - A scan is one local Who-Is for the range of instances in its scope. Before the first Who-Is of
//!   a BACnet/IP port the stack also asks the local network, once, for its number
//!   (What-Is-Network-Number). That question is in no account and no exchange record.
//! - Nothing else. It subscribes to nothing, announces nothing and writes nothing.
//!
//! # Loss and return
//!
//! A request without a usable answer is a miss. After a number of misses in a row
//! ([`Limits::misses_before_offline`]) the device is offline and every point of it is down at once.
//! The driver then asks for a part of the points, at a distance that doubles up to
//! [`Limits::longest_probe_wait`]. When the device answers, every point is read once, and each is
//! current again only with its own new value.
//!
//! A device that answers under another identity is lost at once, as [`DeviceState::Replaced`].
//!
//! When the link fails or the driver has a defect, the task ends, every point is down, and the task
//! starts again after a wait that doubles from one second to a minute. The watched points and their
//! streams stay.
//!
//! [`DeviceState::Replaced`]: crate::contract::DeviceState::Replaced
//!
//! # Why it polls in a loop of its own
//!
//! The stack has a watch hub that batches, subscribes and backs off by itself. The hub sends its own
//! requests, and nothing tells the caller of each one and what came of it, so neither a cause nor an
//! exchange record could be given for them. This driver therefore reads with the device handle, and
//! writes one record for each call of it ([`Covers::Call`]), with the number of requests that the
//! call made. It returns to the hub in v0.2, once the stack reports every request, those of the hub
//! too.
//!
//! [`Covers::Call`]: crate::contract::Covers::Call
//!
//! # When a value arrived
//!
//! Nearly every call is one request, and its values arrived when the call ended. A call that took
//! several requests does not tell which of the answers brought a value. Its values get the time at
//! which the call began, so that none looks fresher than it is.

mod board;
mod connection;
mod halves;
mod network;
mod settings;
mod values;

use std::sync::Arc;

use bacnet_transport::bip::BipTransport;
use bacnet_transport::port::TransportPort;
use bacnet_types::error::Error;
use kelva_base::clock::Clock;
use tokio::sync::oneshot;

use board::Board;
use halves::{Diagnoser, Reader, Writer};
use network::{Network, supervise};
pub use settings::{DeviceSettings, InvalidSettings, IpPort, Limits, NetworkSettings};

use crate::contract::{Driver, DriverTask};

/// Starts the driver on a BACnet/IP port. It returns at once: the port opens in the driver's task,
/// and the health of the network tells whether it did.
///
/// `clock` gives every time that the driver reports.
///
/// # Errors
///
/// [`InvalidSettings`], and nothing is started.
///
/// # Panics
///
/// Outside of a Tokio runtime with time and I/O enabled.
pub fn start(
    port: IpPort,
    settings: NetworkSettings,
    clock: Clock,
) -> Result<Driver, InvalidSettings> {
    let IpPort {
        interface,
        port,
        broadcast,
    } = port;
    start_on(settings, clock, move || {
        Ok(BipTransport::new(interface, port, broadcast))
    })
}

/// Starts the driver over the link that `connect` makes. It is called for the first start and for
/// every one after a failure, and gives a transport that has not started.
///
/// # Errors
///
/// [`InvalidSettings`], and nothing is started.
///
/// # Panics
///
/// Outside of a Tokio runtime with time enabled.
pub fn start_on<T, C>(
    settings: NetworkSettings,
    clock: Clock,
    connect: C,
) -> Result<Driver, InvalidSettings>
where
    T: TransportPort + 'static,
    C: Fn() -> Result<T, Error> + Send + Sync + 'static,
{
    let board = Board::new(settings.check()?, clock);
    let network = Arc::new(Network::<T>::new(board));
    let (stop, stopped) = oneshot::channel();
    let task = tokio::spawn(supervise(Arc::clone(&network), connect, stopped));
    Ok(Driver {
        read: Arc::new(Reader(Arc::clone(&network))),
        write: Box::new(Writer),
        diagnose: Arc::new(Diagnoser(network)),
        task: DriverTask::new(stop, task),
    })
}
