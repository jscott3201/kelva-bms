//! The task that owns the device: it serves the script's requests, runs the fan and reads the
//! temperature sensor.

use std::time::Duration;

use bacnet_device_core::write::local::LocalCommandSource;
use bacnet_objects::traits::BACnetObject;
use bacnet_server::server::BACnetServer;
use bacnet_types::enums::{ErrorClass, ErrorCode, PropertyIdentifier};
use bacnet_types::error::Error;
use bacnet_types::primitives::PropertyValue;
use tokio::sync::{mpsc, oneshot};
use tokio::time::MissedTickBehavior;

use crate::link::ScriptedLink;
use crate::point::{Point, SUPPLY_AIR_CELSIUS};

/// How often the controller reads its fan command and its sensor, as a field controller's program
/// does.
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
        point: Point,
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
        point: Point,
        property: PropertyIdentifier,
        reply: Reply<PropertyValue>,
    },
}

/// One task owns the server and the fan's state, so a script request and a scan never interleave.
pub(crate) struct Controller {
    server: BACnetServer<ScriptedLink>,
    /// What the fan status input was last set to.
    fan_proves: bool,
    /// Whether the script holds the fan status off.
    status_held_off: bool,
    /// What the supply air temperature sensor reads, also while a client has the point out of
    /// service.
    supply_air: PropertyValue,
}

impl Controller {
    /// Takes over a device that has just started, with its fan off.
    pub(crate) fn new(server: BACnetServer<ScriptedLink>) -> Self {
        Self {
            server,
            fan_proves: false,
            status_held_off: false,
            supply_air: PropertyValue::Real(SUPPLY_AIR_CELSIUS),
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
                    if let Err(error) = self.scan().await {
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
                let set = self
                    .server
                    .set_present_value_local(&object, value.clone())
                    .await;
                if set.is_ok() && point == Point::SupplyAirTemperature {
                    self.supply_air = value;
                }
                let _ = reply.send(set);
            }
            Request::HoldFanStatusOff { held, reply } => {
                self.status_held_off = held;
                let _ = reply.send(self.follow_command().await);
            }
            Request::WriteSlot {
                point,
                priority,
                value,
                reply,
            } => {
                let object = point.object();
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
                point,
                property,
                reply,
            } => {
                let object = point.object();
                let read = self.server.read_local(&object, property, None).await;
                let _ = reply.send(read);
            }
        }
    }

    async fn scan(&mut self) -> Result<(), Error> {
        self.follow_command().await?;
        self.follow_sensor().await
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

    /// Makes the supply air temperature read its sensor again once a client has put the point back
    /// in service. An analog input object keeps no sensor value of its own, so the controller does.
    async fn follow_sensor(&mut self) -> Result<(), Error> {
        let input = Point::SupplyAirTemperature.object();
        let property = PropertyIdentifier::PRESENT_VALUE;
        if self.server.read_local(&input, property, None).await? == self.supply_air {
            return Ok(());
        }
        let sensor = self.supply_air.clone();
        let set = self.server.set_present_value_local(&input, sensor).await;
        // The refusal of a point that is out of service: its value is the client's until then.
        let out_of_service =
            Error::protocol(ErrorClass::PROPERTY, ErrorCode::WRITE_ACCESS_DENIED).remote();
        match set {
            Err(refused) if refused.remote() == out_of_service => Ok(()),
            set => set,
        }
    }
}
