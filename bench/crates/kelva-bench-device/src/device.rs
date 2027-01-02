//! The handle a test holds on the simulated device.

use std::error::Error as StdError;
use std::fmt;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;

use bacnet_objects::clock::ClockReader;
use bacnet_objects::device_identity::{DeviceIdentity, build_database_with_extra};
use bacnet_objects::multistate::MultiStateValueObject;
use bacnet_objects::traits::BACnetObject;
use bacnet_server::server::{BACnetServer, ServerConfig};
use bacnet_transport::bip::BipTransport;
use bacnet_transport::bvll::decode_bip_mac;
use bacnet_transport::loopback::LoopbackTransport;
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::answers::{Answers, Flaw, Instead, Segments};
use crate::controller::{Controller, Reply, Request};
use crate::line::InMemoryLink;
use crate::link::{ScriptedLink, Traffic};
use crate::point::Point;

/// The vendor id the device reports. ASHRAE keeps it for itself, so no product has it.
const VENDOR_ID: u16 = 999;

/// The two ends of the in-memory link.
const CLIENT_MAC: [u8; 1] = [1];
const DEVICE_MAC: [u8; 1] = [2];

/// What a test chooses about the device before it starts.
#[derive(Clone)]
pub struct DeviceOptions {
    /// The device instance, 0 to 4,194,302. The start fails on a larger one.
    pub instance: u32,
    /// Where the device reads its local date and time. `None` is a controller that keeps no time:
    /// it has no Local_Date and no Local_Time.
    ///
    /// The device never reads the system clock. Its timers run on Tokio's clock.
    pub clock: Option<Arc<dyn ClockReader>>,
}

impl Default for DeviceOptions {
    /// Device 1001, which keeps no time.
    fn default() -> Self {
        Self {
            instance: 1001,
            clock: None,
        }
    }
}

/// A running simulated controller, and the script's way to steer it.
///
/// Each action returns once the device holds the result, and takes no time on a paused clock.
/// Dropping the handle stops the device too, without waiting for it or reporting a failure.
pub struct SimulatedDevice {
    requests: mpsc::Sender<Request>,
    controller: JoinHandle<Result<(), Error>>,
    traffic: watch::Sender<Traffic>,
    answers: watch::Sender<Answers>,
    mac: Vec<u8>,
}

impl SimulatedDevice {
    /// Starts the device on an in-memory link and returns it with the client's end of that link,
    /// ready for a BACnet client to start on. Use this one with a paused clock.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Bacnet`] when the stack refuses `options`.
    pub async fn start_in_memory(
        options: DeviceOptions,
    ) -> Result<(Self, LoopbackTransport), DeviceError> {
        let (client, device) = LoopbackTransport::pair(&CLIENT_MAC[..], &DEVICE_MAC[..]);
        Ok((Self::start(options, device).await?, client))
    }

    /// Starts the device at the first place of `link`. It takes the place of the device there, if
    /// any: the same one after a restart, or another one at the same address.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Bacnet`] when the stack refuses `options`.
    pub async fn start_on(
        link: &InMemoryLink,
        options: DeviceOptions,
    ) -> Result<Self, DeviceError> {
        Self::start(options, link.device_port(None)).await
    }

    /// Starts the device on `link` at `address`, beside the devices at other addresses. It takes the place
    /// of the device there, if any, as [`Self::start_on`] does at the first place.
    ///
    /// Do not give the node's own address, 127.0.0.1 and port 47808: a device there gets the frames for the node
    /// too.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Bacnet`] when the stack refuses `options`.
    pub async fn start_at(
        link: &InMemoryLink,
        address: SocketAddrV4,
        options: DeviceOptions,
    ) -> Result<Self, DeviceError> {
        Self::start(options, link.device_port(Some(address))).await
    }

    /// Starts the device on UDP at 127.0.0.1 and `port`. Use this one in real time only, and
    /// [`Self::start_on_free_loopback_udp_port`] where any free port will do.
    ///
    /// The device's socket binds 127.0.0.1 itself, so a unicast reaches it from this machine
    /// alone. Beside it the stack binds a listener for broadcasts, which drops a broadcast that
    /// arrived on another network interface before reading it, and a datagram that was not sent
    /// to the broadcast address. The device broadcasts to 127.0.0.1 alone, and holds the port on
    /// 127.0.0.1 while it runs.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Bacnet`] when the stack refuses `options`, or the port is taken. A taken
    /// port carries an I/O error of the kind [`std::io::ErrorKind::AddrInUse`].
    pub async fn start_on_loopback_udp_port(
        options: DeviceOptions,
        port: NonZeroU16,
    ) -> Result<Self, DeviceError> {
        // Its own address as the broadcast address: a broadcast comes back to the device alone.
        let loopback = Ipv4Addr::LOCALHOST;
        let mut transport = BipTransport::new(loopback, port.get(), loopback);
        transport.set_share_port_by_address(true);
        Self::start(options, transport).await
    }

    async fn start(
        options: DeviceOptions,
        transport: impl TransportPort + 'static,
    ) -> Result<Self, DeviceError> {
        let identity = DeviceIdentity::new(options.instance, VENDOR_ID)?
            .with_name("Simulated supply fan controller");
        let objects = Point::ALL.into_iter().map(Point::initial_object);
        let database = build_database_with_extra(&identity, objects.collect::<Result<_, _>>()?)?;
        let config = ServerConfig {
            device: identity,
            ..ServerConfig::default()
        };
        let (traffic, link_traffic) = watch::channel(Traffic::Both);
        let (answers, link_answers) = watch::channel(Answers::default());
        let link = ScriptedLink::new(transport, link_traffic, link_answers);
        // The server's own clock would be the system's, so it starts without one and takes the
        // test's. No client knows the device's address yet.
        let server = BACnetServer::start_clockless(config, database, link)
            .await
            .map_err(Error::from)?;
        server
            .database()
            .write()
            .await
            .set_clock_reader(options.clock);

        let mac = server.local_mac().to_vec();
        let (requests, from_script) = mpsc::channel(1);
        let controller = tokio::spawn(Controller::new(server).run(from_script));
        Ok(Self {
            requests,
            controller,
            traffic,
            answers,
            mac,
        })
    }

    /// The address that the device's own end was made with. A client sends to it, unless the device was moved.
    ///
    /// It is one octet after [`Self::start_in_memory`], and the IPv4 address and port on UDP. On an
    /// [`InMemoryLink`] it is the address that the device said when it joined, or
    /// [`InMemoryLink::DEVICE_MAC`] after [`Self::start_on`], also when the first place was moved before.
    /// It does not follow [`InMemoryLink::move_device`] or [`InMemoryLink::move_device_from`].
    pub fn mac(&self) -> &[u8] {
        &self.mac
    }

    /// Where the device listens on UDP. After [`Self::start_in_memory`] it is `None`, and on an
    /// [`InMemoryLink`] the address of [`Self::mac`], which does not follow a move.
    pub fn udp_address(&self) -> Option<SocketAddrV4> {
        let (ip, port) = decode_bip_mac(&self.mac).ok()?;
        Some(SocketAddrV4::new(ip.into(), port))
    }

    /// Makes the sensor behind an input read `value`.
    ///
    /// A client may take an input out of service and write a value of its own. The sensor can be set
    /// meanwhile too. The point shows the client's value until the client puts it back, and then what
    /// the sensor reads, at once.
    ///
    /// # Errors
    ///
    /// - [`DeviceError::FollowsCommand`] for the fan status: see [`Self::hold_fan_status_off`].
    /// - [`DeviceError::Bacnet`] for a commandable point, which [`Self::write_slot`] writes, and
    ///   for a value the point cannot hold: another type, NaN or an infinity.
    pub async fn set_value(&self, point: Point, value: PropertyValue) -> Result<(), DeviceError> {
        if point == Point::SupplyFanStatus {
            return Err(DeviceError::FollowsCommand);
        }
        self.ask(|reply| Request::SetValue {
            point,
            value,
            reply,
        })
        .await
    }

    /// Holds the fan status off whatever the command is: the belt is broken, or the starter
    /// tripped. A fan that runs stops proving at once.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Stopped`] when the device no longer runs.
    pub async fn hold_fan_status_off(&self) -> Result<(), DeviceError> {
        self.ask(|reply| Request::HoldFanStatusOff { held: true, reply })
            .await
    }

    /// Ends [`Self::hold_fan_status_off`]. The status agrees with the command when this returns,
    /// and follows it from then on, within a tenth of a second of each change.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Stopped`] when the device no longer runs.
    pub async fn release_fan_status(&self) -> Result<(), DeviceError> {
        self.ask(|reply| Request::HoldFanStatusOff { held: false, reply })
            .await
    }

    /// Writes `value` into one slot of a point's priority array, as another system on the network
    /// would, or empties the slot with [`PropertyValue::Null`]. The point is one of the fan controller's or
    /// one that was added.
    ///
    /// Every priority from 1 to 16 is open here, also the ones the node itself never writes: a
    /// life safety system at 1 is a case the node must meet.
    ///
    /// The slot holds the value of another system, but not its name: the device serves the value
    /// source properties of every commandable point, and there this write comes from the device
    /// itself. The stack knows no other source for a local write. To tell writers apart by their
    /// source, write from a second client instead, over UDP.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Bacnet`] for a point with no priority array, a priority outside 1 to 16 and
    /// a value the point cannot hold. The array keeps what it had.
    pub async fn write_slot(
        &self,
        object: impl Into<ObjectIdentifier>,
        priority: u8,
        value: PropertyValue,
    ) -> Result<(), DeviceError> {
        let object = object.into();
        self.ask(|reply| Request::WriteSlot {
            object,
            priority,
            value,
            reply,
        })
        .await
    }

    /// Gives the device a mode selector with the states 1 to 4: the multi-state value `instance`,
    /// commandable, in state 1 until something writes it. It is no [`Point`], because the fan controller
    /// works without it. A write of a state that it does not have is refused.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Stopped`] when the device no longer runs, and [`DeviceError::Bacnet`] when it has one
    /// with this instance.
    pub async fn add_mode_selector(&self, instance: u32) -> Result<ObjectIdentifier, DeviceError> {
        let name = format!("Mode selector {instance}");
        let selector = MultiStateValueObject::new(instance, name, 4)?;
        let object = selector.object_identifier();
        let selector = Box::new(selector);
        self.ask(|reply| Request::Add {
            object: selector,
            reply,
        })
        .await?;
        Ok(object)
    }

    /// The 16 slots of a point's priority array, priority 1 first. An empty slot is
    /// [`PropertyValue::Null`].
    ///
    /// # Errors
    ///
    /// [`DeviceError::Bacnet`] for a point with no priority array.
    pub async fn priority_array(
        &self,
        object: impl Into<ObjectIdentifier>,
    ) -> Result<Vec<PropertyValue>, DeviceError> {
        let property = PropertyIdentifier::PRIORITY_ARRAY;
        match self.read(object.into(), property).await? {
            PropertyValue::List(slots) => Ok(slots),
            _ => Err(Error::unsupported("the priority array is not a list").into()),
        }
    }

    /// The present value the device holds, also while it does not answer.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Stopped`] when the device no longer runs.
    pub async fn value(&self, point: Point) -> Result<PropertyValue, DeviceError> {
        self.read(point.object(), PropertyIdentifier::PRESENT_VALUE)
            .await
    }

    /// Cuts the device off the network. No request reaches it and nothing it sends arrives, and it
    /// keeps running: it holds its values and slots, and the script still works.
    ///
    /// A request is lost when the device's link takes it up, not when the client sends it. One
    /// that still waits for the link when [`Self::resume_answering`] runs arrives after all, so a
    /// test that needs it lost lets the request time out first.
    pub fn stop_answering(&self) {
        self.traffic.send_replace(Traffic::Neither);
    }

    /// Loses everything the device sends, and only that: a request still reaches it and takes
    /// effect, while the client waits for an answer that never comes. A write that timed out may
    /// have landed, and this is the device that shows it.
    pub fn lose_answers(&self) {
        self.traffic.send_replace(Traffic::Inbound);
    }

    /// Ends [`Self::stop_answering`] and [`Self::lose_answers`]. What was lost stays lost, and a
    /// request that the link had not taken up yet arrives.
    pub fn resume_answering(&self) {
        self.traffic.send_replace(Traffic::Both);
    }

    /// Puts `instead` in the place of what the device answers for one property, in every answer to a
    /// ReadPropertyMultiple from now on. The object need not be one the device has. An answer to a
    /// ReadProperty stays as it is.
    pub fn answer_with(
        &self,
        object: ObjectIdentifier,
        property: PropertyIdentifier,
        instead: Instead,
    ) {
        self.answers.send_modify(|answers| {
            answers.instead.insert((object, property), instead);
        });
    }

    /// Makes the device wait for `delay` before it looks at each request. Requests that come in the
    /// meantime wait for their turn.
    pub fn answer_after(&self, delay: Duration) {
        self.answers.send_modify(|answers| answers.delay = delay);
    }

    /// Makes the device reject every ReadPropertyMultiple as a service it does not know, as many
    /// small controllers do.
    pub fn refuse_multiple(&self) {
        self.answers
            .send_modify(|answers| answers.refuses_multiple = true);
    }

    /// Makes the device answer a ReadPropertyMultiple for more than `properties` with an abort, as a device
    /// does whose messages are short.
    pub fn answer_at_most(&self, properties: usize) {
        self.answers
            .send_modify(|answers| answers.most_properties = Some(properties));
    }

    /// Makes the device answer a ReadProperty of the whole list of its objects with an abort, as a device does
    /// whose list is too long for one answer. It gives each element of the list.
    pub fn withhold_whole_list(&self) {
        self.answers
            .send_modify(|answers| answers.withholds_whole_list = true);
    }

    /// Makes the device lose every read that names `object`, alone or with others, as a controller
    /// does that fails over one of its own objects. It answers everything else.
    pub fn ignore(&self, object: ObjectIdentifier) {
        self.answers.send_modify(|answers| {
            answers.ignored.insert(object);
        });
    }

    /// Makes the device lose every read that names more than `most` objects.
    pub fn ignore_more_objects_than(&self, most: usize) {
        self.answers
            .send_modify(|answers| answers.most_objects = Some(most));
    }

    /// Makes the device divide each answer to a ReadPropertyMultiple into `count` segments and wait
    /// for `pause` between one and the next. It does not wait for the node to acknowledge them.
    ///
    /// [`Self::stop_answering`] and [`Self::lose_answers`] end an answer that is on its way.
    pub fn answer_in_segments(&self, count: u8, pause: Duration) {
        let count = count.max(1);
        self.answers.send_modify(|answers| {
            answers.segments = Some(Segments {
                count,
                pause,
                flaw: None,
            })
        });
    }

    /// Makes the device divide its answers as [`Self::answer_in_segments`] does, into two segments or more, with this
    /// `flaw` in each.
    pub fn answer_in_flawed_segments(&self, count: u8, pause: Duration, flaw: Flaw) {
        let segments = Segments {
            count: count.max(2),
            pause,
            flaw: Some(flaw),
        };
        self.answers
            .send_modify(|answers| answers.segments = Some(segments));
    }

    /// Makes the device divide its answer to a ReadProperty of the whole list of its objects in the same way, and
    /// no other answer.
    pub fn send_whole_list_in_segments(&self, count: u8, pause: Duration) {
        let count = count.max(1);
        self.answers.send_modify(|answers| {
            answers.list_segments = Some(Segments {
                count,
                pause,
                flaw: None,
            })
        });
    }

    /// Ends everything that changes the device's answers, from [`Self::answer_with`] to
    /// [`Self::send_whole_list_in_segments`].
    pub fn answer_truly(&self) {
        self.answers.send_replace(Answers::default());
    }

    /// Waits until the device has ended without being told to: a scan that could not reach one
    /// of its points, such as one a client deleted. It waits for good while the device runs.
    /// [`Self::stop`] then gives the cause.
    pub async fn ended(&self) {
        self.requests.closed().await;
    }

    /// Stops the device and waits until it has let go of its link.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Bacnet`] when the device had failed before, or does not stop cleanly.
    pub async fn stop(self) -> Result<(), DeviceError> {
        drop(self.requests);
        match self.controller.await {
            Ok(outcome) => Ok(outcome?),
            Err(_) => Err(DeviceError::Stopped),
        }
    }

    async fn read(
        &self,
        object: ObjectIdentifier,
        property: PropertyIdentifier,
    ) -> Result<PropertyValue, DeviceError> {
        self.ask(|reply| Request::Read {
            object,
            property,
            reply,
        })
        .await
    }

    /// Hands the controller a request and waits for its answer.
    async fn ask<T>(&self, request: impl FnOnce(Reply<T>) -> Request) -> Result<T, DeviceError> {
        let (reply, answer) = oneshot::channel();
        let sent = self.requests.send(request(reply)).await;
        sent.map_err(|_| DeviceError::Stopped)?;
        Ok(answer.await.map_err(|_| DeviceError::Stopped)??)
    }
}

/// Why the simulated device did not start, or did not do what the script asked.
#[derive(Debug)]
pub enum DeviceError {
    /// The BACnet stack refused. The device holds what it held before.
    Bacnet(Error),
    /// The fan status cannot be set: it follows the fan command, or is held off.
    FollowsCommand,
    /// The device did not start on a free port of 127.0.0.1: another program took each port that
    /// it tried, [`SimulatedDevice::FREE_PORT_TRIES`] in all, before the device bound it.
    NoFreePort,
    /// The device no longer runs.
    Stopped,
}

impl fmt::Display for DeviceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bacnet(error) => write!(f, "the simulated device refused: {error}"),
            Self::FollowsCommand => {
                f.write_str("the fan status follows the fan command; hold it off instead")
            }
            Self::NoFreePort => write!(
                f,
                "the simulated device found no free UDP port on 127.0.0.1: another program took \
                 each of the {} it tried",
                SimulatedDevice::FREE_PORT_TRIES
            ),
            Self::Stopped => f.write_str("the simulated device no longer runs"),
        }
    }
}

impl StdError for DeviceError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Bacnet(error) => Some(error),
            Self::FollowsCommand | Self::NoFreePort | Self::Stopped => None,
        }
    }
}

impl From<Error> for DeviceError {
    fn from(error: Error) -> Self {
        Self::Bacnet(error)
    }
}
