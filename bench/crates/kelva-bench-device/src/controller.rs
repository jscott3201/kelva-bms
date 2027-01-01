//! The task that owns the device: it serves the script's requests and runs the fan.

use std::time::Duration;

use bacnet_device_core::write::local::LocalCommandSource;
use bacnet_objects::traits::BACnetObject;
use bacnet_server::server::BACnetServer;
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use tokio::sync::{mpsc, oneshot};
use tokio::time::MissedTickBehavior;

use crate::link::ScriptedLink;
use crate::point::Point;

/// How often the controller reads its fan command, as a field controller's program does.
const SCAN_PERIOD: Duration = Duration::from_millis(100);

/// Where the answer to a script request goes.
pub(crate) type Reply<T> = oneshot::Sender<Result<T, Error>>;

/// What the script asks of the controller.
pub(crate) enum Request {
    /// Make an input read `value`.
    SetValue {
        point: Point,
        value: PropertyValue,
        reply: Reply<()>,
    },
    /// Hold the fan status off, or let it follow the command again.
    HoldFanStatusOff { held: bool, reply: Reply<()> },
    /// Write `value` into one priority slot, as a system other than the node would.
    WriteSlot {
        object: ObjectIdentifier,
        priority: u8,
        value: PropertyValue,
        reply: Reply<()>,
    },
    /// Give the device one more object.
    Add {
        object: Box<dyn BACnetObject>,
        reply: Reply<()>,
    },
    /// Read one property of a point as the device holds it.
    Read {
        object: ObjectIdentifier,
        property: PropertyIdentifier,
        reply: Reply<PropertyValue>,
    },
}

/// One task owns the server and the fan's state, so a script request and a scan never interleave.
pub(crate) struct Controller<T: TransportPort + 'static> {
    server: BACnetServer<ScriptedLink<T>>,
    /// What the fan status input was last set to.
    fan_proves: bool,
    /// Whether the script holds the fan status off.
    status_held_off: bool,
}

impl<T: TransportPort + 'static> Controller<T> {
    /// Takes over a device that has just started, with its fan off.
    pub(crate) fn new(server: BACnetServer<ScriptedLink<T>>) -> Self {
        Self {
            server,
            fan_proves: false,
            status_held_off: false,
        }
    }

    /// Runs the device until the script lets go of it, then stops the server.
    ///
    /// Fails, and stops the server at once, when a scan cannot reach one of its points.
    pub(crate) async fn run(mut self, mut requests: mpsc::Receiver<Request>) -> Result<(), Error> {
        let mut scan = tokio::time::interval(SCAN_PERIOD);
        scan.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let outcome = loop {
            tokio::select! {
                // A request that falls due with a scan goes first, in every run.
                biased;
                request = requests.recv() => match request {
                    Some(request) => self.carry_out(request).await,
                    None => break Ok(()),
                },
                _ = scan.tick() => {
                    if let Err(error) = self.follow_command().await {
                        break Err(error);
                    }
                }
            }
        };
        outcome.and(self.server.stop().await)
    }

    /// A caller that stopped waiting does not need its answer, so a failed send is ignored.
    async fn carry_out(&mut self, request: Request) {
        match request {
            Request::SetValue {
                point,
                value,
                reply,
            } => {
                let object = point.object();
                let set = self.server.set_present_value_local(&object, value);
                let _ = reply.send(set.await);
            }
            Request::HoldFanStatusOff { held, reply } => {
                self.status_held_off = held;
                let _ = reply.send(self.follow_command().await);
            }
            Request::WriteSlot {
                object,
                priority,
                value,
                reply,
            } => {
                let property = PropertyIdentifier::PRESENT_VALUE;
                let source = LocalCommandSource::ServerDevice;
                let write =
                    self.server
                        .write_local(&object, property, None, value, Some(priority), source);
                let _ = reply.send(write.await);
            }
            Request::Add { object, reply } => {
                let _ = reply.send(self.server.database().write().await.add(object));
            }
            Request::Read {
                object,
                property,
                reply,
            } => {
                let read = self.server.read_local(&object, property, None).await;
                let _ = reply.send(read);
            }
        }
    }

    /// Makes the fan status agree with the fan command, unless the script holds it off.
    async fn follow_command(&mut self) -> Result<(), Error> {
        let command = Point::SupplyFanCommand.object();
        let runs = !self.status_held_off && self.server.physical_output_local(&command).await?;
        if runs != self.fan_proves {
            let status = Point::SupplyFanStatus.object();
            self.server.set_physical_input_local(&status, runs).await?;
            self.fan_proves = runs;
        }
        Ok(())
    }
}
