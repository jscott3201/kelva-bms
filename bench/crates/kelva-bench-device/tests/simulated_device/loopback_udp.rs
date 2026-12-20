//! The device on UDP, in real time, as the node binary meets it.

use std::net::{Ipv4Addr, UdpSocket};
use std::time::Duration;

use bacnet_client::client::BACnetClient;
use bacnet_transport::bip::BipTransport;
use bacnet_types::primitives::PropertyValue::Real;
use kelva_bench_device::{ACTIVE, DeviceOptions, INACTIVE, Point, SimulatedDevice};
use tokio::time::timeout;

use crate::support::{Client, REQUEST_TIMEOUT, client_config, went_unanswered};

async fn start() -> SimulatedDevice {
    SimulatedDevice::start_on_loopback_udp(DeviceOptions::default())
        .await
        .unwrap()
}

async fn client_of(device: &SimulatedDevice, request_timeout: Duration) -> Client<BipTransport> {
    let loopback = Ipv4Addr::LOCALHOST;
    let transport = BipTransport::new(loopback, 0, loopback);
    let config = client_config(request_timeout);
    Client {
        bacnet: BACnetClient::start(config, transport).await.unwrap(),
        device_mac: device.mac().to_vec(),
    }
}

#[tokio::test]
async fn a_client_reads_and_commands_the_device_over_udp() {
    let device = start().await;
    let client = client_of(&device, REQUEST_TIMEOUT).await;
    device
        .set_value(Point::SupplyAirTemperature, Real(21.5))
        .await
        .unwrap();
    let temperature = client.read(Point::SupplyAirTemperature).await.unwrap();
    assert_eq!(temperature, Real(21.5));

    let fan = Point::SupplyFanCommand;
    assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), INACTIVE);
    client.write(fan, 8, ACTIVE).await.unwrap();
    assert_eq!(device.priority_array(fan).await.unwrap()[7], ACTIVE);
    let proves = async { while client.read(Point::SupplyFanStatus).await.unwrap() != ACTIVE {} };
    timeout(REQUEST_TIMEOUT, proves).await.unwrap();
}

#[tokio::test]
async fn a_silent_device_leaves_a_udp_request_unanswered_until_it_comes_back() {
    let device = start().await;
    let hasty = client_of(&device, Duration::from_millis(50)).await;
    device.stop_answering();
    let outcome = hasty.read(Point::SupplyFanStatus).await;
    assert!(went_unanswered(&outcome), "{outcome:?}");

    device.resume_answering();
    let patient = client_of(&device, REQUEST_TIMEOUT).await;
    let status = patient.read(Point::SupplyFanStatus).await;
    assert_eq!(status.unwrap(), INACTIVE);
}

#[tokio::test]
async fn each_device_takes_a_free_port_on_loopback() {
    let (one, other) = (start().await, start().await);
    let (one, other) = (one.udp_address().unwrap(), other.udp_address().unwrap());
    assert_ne!(one.port(), other.port());
    for address in [one, other] {
        assert_eq!(*address.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(address.port(), 0);
    }
}

#[tokio::test]
async fn a_datagram_that_is_not_bacnet_does_not_stop_the_device() {
    let device = start().await;
    let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = device.udp_address().unwrap();
    for junk in [
        &b""[..],
        b"\x81",
        b"\x81\x0a\xff\xff\x01\x04",
        b"\x81\x0a\x00\x06\x01\x04",
        &[0xFF; 1400],
    ] {
        sender.send_to(junk, address).unwrap();
    }
    let client = client_of(&device, REQUEST_TIMEOUT).await;
    let status = client.read(Point::SupplyFanStatus).await;
    assert_eq!(status.unwrap(), INACTIVE);
}
