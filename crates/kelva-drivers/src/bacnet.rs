//! The BACnet driver: one network, one device, read by polling and written to on order.
//!
//! [`start`] opens a BACnet/IP port and gives the driver's halves. [`start_on`] does the same over
//! any other link of the stack, which is how tests run it in memory.
//!
//! # What it sends
//!
//! - At every poll interval it reads the watched points with ReadPropertyMultiple, as many in one
//!   request as fit. A device that does not know that service is read one property at a time, a few
//!   points in one call.
//! - Every read also asks for the device's own identity, first. Values count only when the device says
//!   that it is the one configured, so a device that was put in the place of another is found out in the
//!   same answer and none of its values is taken for the other's. A read that takes several requests asks
//!   for it again at its end, and none of its values counts unless the configured device was there both
//!   times. One that was away only in between, with another in its place, is not found out. Only the
//!   device instance is compared, not the vendor or the model: a new device that was given the old one's
//!   instance is taken for it.
//! - A request goes out once. The next regular read is the second try.
//! - While another device answers and has not said which one it is, each probe also asks for the
//!   identity under the instance that stands for any device, so that the health can name it.
//! - A scan is one local Who-Is for the range of instances in its scope. Before the first Who-Is of
//!   a BACnet/IP port the stack also asks the local network, once, for its number
//!   (What-Is-Network-Number). That question has an exchange record of its own, and no account counts it. A scan whose link
//!   fails under it fails as well, also when it had found devices by then.
//! - Nothing else by itself. It subscribes to nothing and announces nothing.
//! - A write or a release that command authority orders is one WriteProperty of the present value, at the
//!   priority of the order. It goes out between two reads of the device's identity and the priority array,
//!   and never a second time. After a release the stack reads the array once more by itself. The link lets
//!   nothing else out that could change anything, whoever sends it.
//!
//! A cycle of reads that takes longer than the poll interval counts in
//! [`NetworkHealth::late_polls`], and the network is degraded for as long as that goes on.
//!
//! [`NetworkHealth::late_polls`]: crate::contract::NetworkHealth::late_polls
//!
//! # Loss and return of the device
//!
//! A request without a usable answer is a miss. After a number of misses in a row
//! ([`Limits::misses_before_offline`]) the device is offline and every point of it is down at once. The
//! last of the misses has to be in a call for one point. If it was not, because several calls of one
//! round went unanswered, one more call for one point decides. No more calls than that are waited for,
//! however many points there are.
//!
//! The driver then asks for one point, at a distance that doubles up to
//! [`Limits::longest_probe_wait`]. When the device answers, every point is read once, and each is
//! current again only with its own new value.
//!
//! A device that answers under another identity is lost at once, as [`DeviceState::Replaced`]. Any call
//! can bring that news: a regular read or a probe, a read of a point now, an inventory, and a scan, as
//! soon as it hears an I-Am with another instance from the configured address. A station that announces
//! several instances at one address looks replaced then, until the next regular read.
//!
//! The device is back when the one that was configured answers a regular read or a probe, and not
//! before: the other one may fall silent, the link may be opened anew and the driver may fail and start
//! again. An answer of the right device to any other call ends nothing. Nor does the answer to a read
//! that began before the other device was found: calls run beside each other, and what one of them asked
//! before is older news, however late it ends. Its values are dropped, and the device is asked again after
//! a poll interval. There is no call yet by which a person confirms the new one.
//! [`WriteHalf::may_write`] tells whether a write may go, and [`WriteHalf::may_release`] whether one may be
//! ended. A device that is lost is written nothing, but a release is tried: it asks the device who it is
//! first, and that decides.
//!
//! [`DeviceState::Replaced`]: crate::contract::DeviceState::Replaced
//! [`WriteHalf::may_write`]: crate::contract::WriteHalf::may_write
//! [`WriteHalf::may_release`]: crate::contract::WriteHalf::may_release
//!
//! # A point that is never answered
//!
//! A device may answer, and yet never when a certain object is in the request, or never to a large
//! request. The points of a call without an answer are therefore set apart from the others. They are
//! asked for after a proof that the device is there: the answer to another call in the same round, or
//! else to a call for a single point. From then on a miss speaks against the points, unless the device
//! turns out to be lost. After [`Limits::misses_before_offline`] misses such a point is asked for by
//! itself. If that is not answered either, the point is down alone, with the reason, and is asked for
//! again at a distance that doubles up to [`Limits::longest_probe_wait`]. All other points are read
//! as usual.
//!
//! What it costs beside the regular reads, for a number of points *n* in the call:
//!
//! - until the point is found, one request more after as many misses in a row as the limit, and at most
//!   one in a round without another answer, to see that the device is there; the same call again up to
//!   the limit of misses; and then *n* calls for one point each. At most one call that is not answered
//!   runs into the next regular read, so the others are not held up by more than that one;
//! - after that, one request for each such point in each longest probe wait.
//!
//! A device that left a call for several points unanswered until the limit is asked for half as many
//! at a time, until a single point turns out to be the cause or a day is over. It stays so when the
//! device is lost and returns. A device that answers no large request so loses a few reads once a day.
//! With many points it takes about a minute until the driver has found a size that the device answers.
//!
//! The call that decides whether the device is there is for one point, and that one may be silent
//! too. The driver takes the one that speaks best: with the fewest misses, and the youngest answer. If
//! it is silent all the same, the device is offline although it is there, until a probe for another
//! point is answered. With a few silent points that is rare. With many it happens, once, before they
//! are found.
//!
//! A device that answers for none of the watched points cannot be told from one that is gone, and
//! counts as offline.
//!
//! # Failures of the link and of the driver
//!
//! When the link fails or the driver has a defect, the task ends, every point is down, and the task
//! starts again after a wait that doubles from one second to a minute. The watched points and their
//! streams stay. A link that hears nothing any more has failed, also when it can still send. The stack says
//! so, and why, as soon as its port has stopped receiving, and the text of the failure names the reason. A
//! UDP port stops at once when its socket is closed or broken. Errors that may pass it bears for ten seconds
//! in a row, and stops then. Whatever the reason is, it is a failure while the driver reads, because the
//! driver closes a link only when it has ended its reads. Every call under way then fails at once, also one
//! that waits for the pace, and that is no miss of the device. A write that had gone out may have been
//! carried out.
//!
//! A link may be deaf without a sign of it. So while the device is silent, the driver also closes the
//! link after a probe and opens it again, at most once in each [`Limits::longest_probe_wait`]. That is
//! counted in [`NetworkHealth::reopened`] and is no failure. It cuts off no other call and no order: the
//! driver waits until none is under way, and goes on to ask the device over the old link meanwhile. New
//! calls may stand behind that wait. An order does so only while the link is closed and opened.
//!
//! [`NetworkHealth::reopened`]: crate::contract::NetworkHealth::reopened
//!
//! # Calls beside the regular reads
//!
//! The stack sends one request at a time to a device. Scans, inventories and reads of a point now
//! take turns, one call at a time for each kind of [`Cause`](crate::contract::Cause), so that however
//! many wait, few of them stand before a regular read. Each runs in a task of its own until it ends, its
//! caller drops it or the driver is stopped, so a caller that does not come back for the answer holds
//! up nothing, neither the reads nor the port. A device that is lost is not asked for a point now: the
//! call is refused at once.
//!
//! # Orders among the reads
//!
//! Everybody who asks the device something stands in one line before it, first come, first served. Reads go
//! beside each other there. A write, a release and a look at the levels have the device for themselves from
//! the first step to the last, and the regular reads wait meanwhile. So no write goes out while the answer
//! that tells of another device is on its way, and an order waits for one call of the regular reads and not
//! for the rest of the round. With a device that answers everything in one request that is one request. With
//! one that reads one property at a time it is a call for a few points, and
//! [`Limits::longest_call`] is the bound. An inventory, which can take minutes, is made of such calls too:
//! one that takes longer is given up and asked for again in smaller parts, behind the order that waits.
//!
//! A scan asks everybody, so it stands in no line.
//!
//! # Why it polls in a loop of its own
//!
//! The stack has a watch hub that batches, subscribes and backs off by itself. The hub sends its own requests, which no
//! call of the driver knows. This driver reads with the device handle instead, one call after the other.
//!
//! # What the exchange log has
//!
//! One record for each call of the driver ([`Covers::Call`]), with what the driver makes of it and the number of its
//! requests. And one for each request, as the stack tells how it ended ([`Covers::Request`]): with the number, the cause
//! and the operation of its call, or as the stack's own. The requests of a call stand before the call. A request in
//! several parts is one record, and so is one whose answer comes in parts.
//!
//! For a request that writes, the gate before the link knows more than the stack. When the link refused the frame after it
//! was handed over, nobody knows whether it went out, and the record says that the link failed.
//!
//! No record slows its request down. It waits in a queue until the call ends, until somebody asks for the log or the
//! health, or for a second at the most. One that finds the queue full is dropped and counted in
//! [`NetworkHealth::unrecorded`]. Some frames of the stack's own tasks have no record at all: queries about
//! routers and routes, and the question for the network's number outside of a scan. They are rare, and no
//! point waits for them. Nor has the question of a scan that is given up while the link still sends it.
//!
//! [`Covers::Call`]: crate::contract::Covers::Call
//! [`Covers::Request`]: crate::contract::Covers::Request
//! [`NetworkHealth::unrecorded`]: crate::contract::NetworkHealth::unrecorded
//!
//! # When a value arrived
//!
//! Nearly every call is one request, and its values arrived when the call ended. That is exact to the
//! request timeout: a value may have waited that long in an answer of several parts. Where it could be
//! more, because the parts took longer or the call took several requests, the values get the time at
//! which the call began, so that none looks fresher than it is.
//!
//! Between two parts of an answer the driver waits for one request timeout, and for a call as a whole
//! for [`Limits::longest_call`].

mod board;
mod connection;
mod gate;
mod halves;
mod listening;
mod network;
mod scanning;
mod settings;
mod values;
mod writing;

use std::sync::Arc;

use bacnet_transport::bip::BipTransport;
use bacnet_transport::port::TransportPort;
use bacnet_types::error::Error;
use kelva_base::clock::Clock;
use kelva_base::supervision::Heartbeat;
use tokio::sync::oneshot;

use board::Board;
use halves::{Diagnoser, Reader};
use network::{Network, supervise};
pub use settings::{DeviceSettings, InvalidSettings, IpPort, Limits, NetworkSettings};
use writing::Writer;

use crate::contract::{Driver, DriverTask};

/// The commit of the BACnet stack that the driver is built with, as 40 hexadecimal digits.
///
/// A site revision names it among the pins of the build that checked it. The stack does not say its own
/// commit, so it stands here, and `scripts/check-pins.sh` refuses any other than that of the root
/// `Cargo.toml`.
pub const STACK_COMMIT: &str = "f0c4b43f240f03d6cdceb0195a1e10891877ca37";

/// Starts the driver on a BACnet/IP port. It returns at once: the port opens in the driver's task,
/// and the health of the network tells whether it did.
///
/// `clock` gives every time that the driver reports. The task marks `heartbeat` while it reads, and while it waits: for
/// the next poll, for an answer, until the link is open or until it opens it again. A link that does not open within ten
/// seconds has failed.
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
    heartbeat: Heartbeat,
) -> Result<Driver, InvalidSettings> {
    let IpPort {
        interface,
        port,
        broadcast,
    } = port;
    start_on(settings, clock, heartbeat, move || {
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
    heartbeat: Heartbeat,
    connect: C,
) -> Result<Driver, InvalidSettings>
where
    T: TransportPort + 'static,
    C: Fn() -> Result<T, Error> + Send + Sync + 'static,
{
    let board = Board::new(settings.check()?, clock, heartbeat);
    let network = Arc::new(Network::<T>::new(board));
    let (stop, stopped) = oneshot::channel();
    let task = tokio::spawn(supervise(Arc::clone(&network), connect, stopped));
    Ok(Driver {
        read: Arc::new(Reader::new(Arc::clone(&network))),
        write: Box::new(Writer::new(Arc::clone(&network))),
        diagnose: Arc::new(Diagnoser(network)),
        task: DriverTask::new(stop, task),
    })
}
