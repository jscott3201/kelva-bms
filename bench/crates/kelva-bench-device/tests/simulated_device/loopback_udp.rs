//! The device on UDP, in real time, as the node binary meets it.

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use bacnet_transport::bip::BipTransport;
use bacnet_types::error::Error;
use bacnet_types::primitives::PropertyValue::Real;
use kelva_bench_device::{ACTIVE, DeviceOptions, INACTIVE, Point, SimulatedDevice};
use tokio::time::timeout;

use crate::support::{
    Client, REQUEST_TIMEOUT, free_port, udp_client, udp_client_at, went_unanswered,
};

/// How long a request waits for an answer that must not come. Over loopback the device answers
/// within milliseconds.
const NO_ANSWER_WAIT: Duration = Duration::from_millis(300);

async fn start() -> SimulatedDevice {
    SimulatedDevice::start_on_free_loopback_udp_port(DeviceOptions::default())
        .await
        .unwrap()
}

async fn client_of(device: &SimulatedDevice, request_timeout: Duration) -> Client<BipTransport> {
    udp_client(device.mac().to_vec(), request_timeout).await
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

/// A client on the wildcard address would hold its port on every address of the machine.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_client_binds_127_0_0_1_itself_and_leaves_its_port_on_another_address() {
    let device = start().await;
    let client = client_of(&device, REQUEST_TIMEOUT).await;
    let mac = client.bacnet.local_mac();
    assert_eq!(mac[..4], Ipv4Addr::LOCALHOST.octets());
    let port = u16::from_be_bytes([mac[4], mac[5]]);
    UdpSocket::bind((Ipv4Addr::new(127, 0, 0, 2), port)).unwrap();
}

#[tokio::test]
async fn a_port_that_another_socket_takes_first_is_given_up_for_another_client_port() {
    let device = start().await;
    let holder = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let taken = holder.local_addr().unwrap().port();
    let mut probes = 0;
    let probe = || {
        probes += 1;
        if probes == 1 { taken } else { free_port() }
    };
    let started = udp_client_at(device.mac().to_vec(), REQUEST_TIMEOUT, probe).await;
    let status = started.unwrap().read(Point::SupplyFanStatus).await;
    assert_eq!((status.unwrap(), probes), (INACTIVE, 2));
}

#[tokio::test]
async fn a_client_whose_every_port_is_taken_gives_up_after_five() {
    let holder = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let taken = holder.local_addr().unwrap().port();
    let mut probes = 0;
    let probe = || {
        probes += 1;
        taken
    };
    let refused = udp_client_at(Vec::new(), REQUEST_TIMEOUT, probe).await;
    let refused = refused.err().unwrap();
    let is_taken = matches!(&refused, Error::Transport(os) if os.kind() == ErrorKind::AddrInUse);
    assert!(is_taken, "{refused}");
    assert_eq!(probes, SimulatedDevice::FREE_PORT_TRIES);
}

#[tokio::test]
async fn a_client_whose_start_fails_for_another_reason_is_tried_once() {
    let mut probes = 0;
    // The stack binds one address only at a port that it is given, so it refuses port 0.
    let probe = || {
        probes += 1;
        0
    };
    let refused = udp_client_at(Vec::new(), REQUEST_TIMEOUT, probe).await;
    let refused = refused.err().unwrap();
    let is_refused =
        matches!(&refused, Error::Transport(os) if os.kind() == ErrorKind::InvalidInput);
    assert!(is_refused, "{refused}");
    assert_eq!(probes, 1);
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

/// An IPv4 address of this machine that is not a loopback one: the one it would send from toward
/// an address elsewhere. "Connecting" a UDP socket only chooses the route and sends nothing.
/// `None` on a machine with no such route.
fn an_address_of_this_machine_beside_loopback() -> Option<Ipv4Addr> {
    // On the wildcard address: bound to 127.0.0.1, a socket finds no way to an address elsewhere.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // 192.0.2.1 is kept for documentation (RFC 5737) and names no machine.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(own) if !own.is_loopback() && !own.is_unspecified() => Some(own),
        _ => None,
    }
}

/// A whole datagram that asks the device for its object name: the B/IP header of a unicast, a
/// network header that wants a reply, and a confirmed ReadProperty.
fn read_of_the_object_name() -> Vec<u8> {
    // The device object: object type 8 in the top ten bits, the instance below.
    let device = ((8 << 22) | DeviceOptions::default().instance).to_be_bytes();
    // B/IP, Original-Unicast-NPDU, 17 octets in all.
    let mut datagram = vec![0x81, 0x0A, 0x00, 0x11];
    // Network layer version 1, a reply is expected.
    datagram.extend_from_slice(&[0x01, 0x04]);
    // A confirmed request that takes answers up to 1476 octets, invoke id 1, ReadProperty.
    datagram.extend_from_slice(&[0x00, 0x05, 0x01, 0x0C]);
    // Context tag 0, four octets: the object.
    datagram.push(0x0C);
    datagram.extend_from_slice(&device);
    // Context tag 1, one octet: Object_Name (77).
    datagram.extend_from_slice(&[0x19, 0x4D]);
    assert_eq!(datagram.len(), 0x11);
    datagram
}

/// A request to the device's port on another address of this machine gets no answer, as the issue
/// asks. This guards that outcome, not the bind: it would hold with the device on the wildcard
/// address too, on every OS, because the stack drops a unicast that was not sent to the device's
/// own address. The guard of the
/// bind itself is `the_device_binds_127_0_0_1_itself_and_leaves_the_port_on_another_address`, on
/// Linux. The request goes to this machine itself and never leaves it.
#[tokio::test]
async fn a_request_to_another_address_of_this_machine_gets_no_answer() {
    let Some(other) = an_address_of_this_machine_beside_loopback() else {
        eprintln!("skipped: this machine has no IPv4 address beside loopback to send to");
        return;
    };
    let device = start().await;
    let port = device.udp_address().unwrap().port();
    let asker = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let request = read_of_the_object_name();
    let mut answer = [0; 1500];

    // The same request on 127.0.0.1 is answered, so the one below is one the device would answer.
    asker
        .send_to(&request, (Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let heard = timeout(REQUEST_TIMEOUT, asker.recv_from(&mut answer)).await;
    let (_, from) = heard.unwrap().unwrap();
    assert_eq!(from, SocketAddr::from((Ipv4Addr::LOCALHOST, port)));

    asker.send_to(&request, (other, port)).await.unwrap();
    // Only the wait running out is no answer. A receive that fails is something else, and fails
    // the test with what it found.
    let heard = timeout(NO_ANSWER_WAIT, asker.recv_from(&mut answer)).await;
    assert!(heard.is_err(), "{other}:{port} answered: {heard:?}");
}

/// Bound to 127.0.0.1 itself, the device leaves its port free on every other address; on the
/// wildcard address it would hold it on all of them. Linux has the whole of 127.0.0.0/8 on
/// loopback; macOS has only 127.0.0.1 unless a person adds another.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_device_binds_127_0_0_1_itself_and_leaves_the_port_on_another_address() {
    let device = start().await;
    let port = device.udp_address().unwrap().port();
    UdpSocket::bind((Ipv4Addr::new(127, 0, 0, 2), port)).unwrap();
    device.stop().await.unwrap();
}
