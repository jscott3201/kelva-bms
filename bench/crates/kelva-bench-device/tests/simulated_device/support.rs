//! What the tests share: a BACnet client beside the device, and the values it reads.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::Duration;

use bacnet_client::client::{BACnetClient, ClientConfig, RequestSettings};
use bacnet_encoding::primitives::{decode_application_value, encode_property_value};
use bacnet_transport::bip::BipTransport;
use bacnet_transport::loopback::LoopbackTransport;
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::{AbortReason, ObjectType, PropertyIdentifier};
use bacnet_types::error::{Error, RemoteError};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bytes::BytesMut;
use kelva_bench_device::{DeviceOptions, Point, SimulatedDevice};

/// How long a client waits for an answer. It never asks twice.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);

/// Longer than the controller needs to act on a changed command.
pub const ONE_SCAN: Duration = Duration::from_millis(150);

pub fn client_config(timeout: Duration) -> ClientConfig {
    ClientConfig {
        requests: RequestSettings::new()
            .with_apdu_timeout(timeout)
            .with_apdu_retries(0),
        ..ClientConfig::default()
    }
}

/// A client and the address of the one device it talks to.
pub struct Client<T: TransportPort + 'static> {
    pub bacnet: BACnetClient<T>,
    pub device_mac: Vec<u8>,
}

/// A device on the in-memory link with a client beside it, for tests on the paused clock.
pub async fn start(options: DeviceOptions) -> (SimulatedDevice, Client<LoopbackTransport>) {
    let (device, link) = SimulatedDevice::start_in_memory(options).await.unwrap();
    let config = client_config(REQUEST_TIMEOUT);
    let client = Client {
        bacnet: BACnetClient::start(config, link).await.unwrap(),
        device_mac: device.mac().to_vec(),
    };
    (device, client)
}

/// How many ports a client on UDP tries before it gives up.
pub const PORTS_TRIED: u8 = 5;

/// A client on UDP at 127.0.0.1 and a free port of it, beside the device at `device_mac`.
pub async fn udp_client(device_mac: Vec<u8>, timeout: Duration) -> Client<BipTransport> {
    udp_client_at(device_mac, timeout, free_port).await.unwrap()
}

/// [`udp_client`], with `probe` to find a free port.
///
/// The stack binds one address only at a port that it is given. So the port is found first and let
/// go of, and when another socket takes it in between, the start tries another one.
///
/// # Errors
///
/// The start failed for another reason, or each of [`PORTS_TRIED`] ports was taken.
pub async fn udp_client_at(
    device_mac: Vec<u8>,
    timeout: Duration,
    mut probe: impl FnMut() -> u16,
) -> Result<Client<BipTransport>, Error> {
    let loopback = Ipv4Addr::LOCALHOST;
    let mut tried = 0;
    loop {
        let mut transport = BipTransport::new(loopback, probe(), loopback);
        // Binds 127.0.0.1 itself, and not every address of this machine.
        transport.set_share_port_by_address(true);
        tried += 1;
        match BACnetClient::start(client_config(timeout), transport).await {
            Err(Error::Transport(os))
                if os.kind() == ErrorKind::AddrInUse && tried < PORTS_TRIED => {}
            started => {
                let bacnet = started?;
                return Ok(Client { bacnet, device_mac });
            }
        }
    }
}

/// A UDP port of 127.0.0.1 that nothing held a moment ago.
pub fn free_port() -> u16 {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    socket.local_addr().unwrap().port()
}

impl<T: TransportPort + 'static> Client<T> {
    /// Every value that the device sends for one property. An array has one for each element.
    pub async fn read_all(
        &self,
        object: ObjectIdentifier,
        property: PropertyIdentifier,
    ) -> Result<Vec<PropertyValue>, Error> {
        let read = self
            .bacnet
            .read_property(&self.device_mac, object, property, None);
        let encoded = read.await?.property_value;
        let (mut values, mut at) = (Vec::new(), 0);
        while at < encoded.len() {
            let (value, next) = decode_application_value(&encoded, at)?;
            values.push(value);
            at = next;
        }
        Ok(values)
    }

    /// The present value of a point, as a driver reads it.
    pub async fn read(&self, point: Point) -> Result<PropertyValue, Error> {
        let property = PropertyIdentifier::PRESENT_VALUE;
        let values = self.read_all(point.object(), property).await?;
        let [value] = <[PropertyValue; 1]>::try_from(values).unwrap();
        Ok(value)
    }

    /// Writes one slot of a point's priority array, as the node does. `Null` releases it.
    pub async fn write(
        &self,
        point: Point,
        priority: u8,
        value: PropertyValue,
    ) -> Result<(), Error> {
        let property = PropertyIdentifier::PRESENT_VALUE;
        self.write_property(point.object(), property, value, Some(priority))
            .await
    }

    /// Takes a point out of service, so that a client decides its value, or puts it back.
    pub async fn put_out_of_service(&self, point: Point, out: bool) {
        let property = PropertyIdentifier::OUT_OF_SERVICE;
        let value = PropertyValue::Boolean(out);
        let write = self.write_property(point.object(), property, value, None);
        write.await.unwrap();
    }

    pub async fn write_property(
        &self,
        object: ObjectIdentifier,
        property: PropertyIdentifier,
        value: PropertyValue,
        priority: Option<u8>,
    ) -> Result<(), Error> {
        let mut encoded = BytesMut::new();
        encode_property_value(&mut encoded, &value)?;
        let (to, encoded) = (&self.device_mac, encoded.to_vec());
        self.bacnet
            .write_property(to, object, property, None, encoded, priority)
            .await
    }
}

pub fn device_object(options: &DeviceOptions) -> ObjectIdentifier {
    ObjectIdentifier::new(ObjectType::DEVICE, options.instance).unwrap()
}

/// Whether a request failed because no answer came.
pub fn went_unanswered<V>(outcome: &Result<V, Error>) -> bool {
    matches!(
        outcome,
        Err(Error::Remote(RemoteError::Abort { reason, .. }))
            if *reason == AbortReason::TSM_TIMEOUT
    )
}
