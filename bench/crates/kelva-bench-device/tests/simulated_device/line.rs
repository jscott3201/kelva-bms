//! The in-memory link whose ends come and go.

use std::time::Duration;

use bacnet_client::client::{BACnetClient, ReceiveEnd};
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::error::Error;
use bacnet_types::primitives::PropertyValue::Real;
use bytes::Bytes;
use kelva_bench_device::{DeviceOptions, InMemoryLink, NodePort, Point, SimulatedDevice};

use crate::support::{
    Client, ONE_SCAN, REQUEST_TIMEOUT, client_config, device_object, went_unanswered,
};

async fn client_on(link: &InMemoryLink) -> Client<NodePort> {
    let started = BACnetClient::start(client_config(REQUEST_TIMEOUT), link.node_port());
    Client {
        bacnet: started.await.unwrap(),
        device_mac: InMemoryLink::DEVICE_MAC.to_vec(),
    }
}

fn device(instance: u32) -> DeviceOptions {
    DeviceOptions {
        instance,
        clock: None,
    }
}

#[tokio::test(start_paused = true)]
async fn a_device_can_be_restarted_or_replaced_under_a_client_that_stays() {
    let link = InMemoryLink::new();
    let client = client_on(&link).await;
    let nobody = client.read(Point::SupplyAirTemperature).await;
    assert!(went_unanswered(&nobody), "{nobody:?}");

    let first = SimulatedDevice::start_on(&link, device(1001))
        .await
        .unwrap();
    first
        .set_value(Point::SupplyAirTemperature, Real(21.5))
        .await
        .unwrap();
    assert_eq!(
        client.read(Point::SupplyAirTemperature).await.unwrap(),
        Real(21.5)
    );
    first.stop().await.unwrap();
    let gone = client.read(Point::SupplyAirTemperature).await;
    assert!(went_unanswered(&gone), "{gone:?}");

    let _restarted = SimulatedDevice::start_on(&link, device(1001))
        .await
        .unwrap();
    assert_eq!(
        client.read(Point::SupplyAirTemperature).await.unwrap(),
        Real(13.0)
    );

    let _other = SimulatedDevice::start_on(&link, device(1002))
        .await
        .unwrap();
    let name = PropertyIdentifier::OBJECT_IDENTIFIER;
    let old = client.read_all(device_object(&device(1001)), name).await;
    assert!(matches!(old, Err(Error::Remote(_))), "{old:?}");
    let new = client.read_all(device_object(&device(1002)), name).await;
    assert!(new.is_ok(), "{new:?}");
}

#[tokio::test(start_paused = true)]
async fn a_node_that_is_cut_off_cannot_send_or_open_a_port_until_it_is_reconnected() {
    let link = InMemoryLink::new();
    let _device = SimulatedDevice::start_on(&link, DeviceOptions::default())
        .await
        .unwrap();
    let client = client_on(&link).await;
    client.read(Point::Freezestat).await.unwrap();
    let sent = link.sent_by_node().len();

    link.cut_off_node();
    let refused = client.read(Point::Freezestat).await;
    assert!(matches!(refused, Err(Error::Transport(_))), "{refused:?}");
    let config = client_config(REQUEST_TIMEOUT);
    assert!(BACnetClient::start(config, link.node_port()).await.is_err());
    assert_eq!(link.sent_by_node().len(), sent);

    link.reconnect_node();
    let second = client_on(&link).await;
    second.read(Point::Freezestat).await.unwrap();
    assert_eq!(link.sent_by_node().len(), sent + 1);
    tokio::time::sleep(ONE_SCAN + Duration::from_secs(1)).await;
    assert_eq!(
        link.sent_by_node().len(),
        sent + 1,
        "a client sends nothing by itself"
    );
}

#[tokio::test(start_paused = true)]
async fn a_port_whose_receive_side_ends_still_sends_and_hears_nothing_until_a_new_one_opens() {
    // The stack ends a request at once when it can have no answer any more. Of silence it knows nothing.
    let is_told = |read: &Result<_, _>| matches!(read, Err(Error::ReceiveEnded { sent: true }));
    let link = InMemoryLink::new();
    let _device = SimulatedDevice::start_on(&link, DeviceOptions::default())
        .await
        .unwrap();
    for (end, has_sign) in [
        (InMemoryLink::end_receiving as fn(&InMemoryLink), true),
        (InMemoryLink::silence_receiving, false),
    ] {
        let client = client_on(&link).await;
        client.read(Point::Freezestat).await.unwrap();
        let sent = link.sent_by_node().len();
        end(&link);
        let deaf = client.read(Point::Freezestat).await;
        assert_eq!(is_told(&deaf), has_sign, "{deaf:?}");
        assert_eq!(went_unanswered(&deaf), !has_sign, "{deaf:?}");
        assert_eq!(link.sent_by_node().len(), sent + 1);
        let again = client_on(&link).await;
        again.read(Point::Freezestat).await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn only_an_ended_receive_side_tells_the_port() {
    let link = InMemoryLink::new();
    let mut port = link.node_port();
    let mut from_link = port.start().await.unwrap();
    link.hand_to_node(Bytes::from_static(&[1]));
    assert_eq!(from_link.recv().await.unwrap().npdu.as_ref(), [1]);

    link.silence_receiving();
    link.hand_to_node(Bytes::from_static(&[2]));
    let wait = tokio::time::timeout(REQUEST_TIMEOUT, from_link.recv()).await;
    assert!(wait.is_err(), "{wait:?}");

    let mut from_link = port.start().await.unwrap();
    link.end_receiving();
    assert!(from_link.recv().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_client_learns_whether_somebody_closed_its_port_or_the_receive_side_just_ended() {
    for (end, learnt) in [
        (
            InMemoryLink::end_receiving as fn(&InMemoryLink),
            ReceiveEnd::LinkClosed,
        ),
        (InMemoryLink::close_node, ReceiveEnd::LinkStopped),
    ] {
        let link = InMemoryLink::new();
        let client = client_on(&link).await.bacnet;
        assert_eq!(client.receive_end(), None);
        end(&link);
        assert_eq!(client.receive_ended().await, learnt);
    }
}

#[tokio::test]
async fn a_port_was_closed_on_purpose_from_its_stop_until_it_starts_again() {
    let link = InMemoryLink::new();
    let mut port = link.node_port();
    for end in ["stop", "abort", "past its owner"] {
        let mut received = port.start().await.unwrap();
        assert!(!port.closed_on_purpose(), "{end}");
        match end {
            "stop" => port.stop().await.unwrap(),
            "abort" => port.abort(),
            _ => link.close_node(),
        }
        assert!(received.recv().await.is_none(), "{end}");
        assert!(port.closed_on_purpose(), "{end}");
    }
}

#[tokio::test]
async fn a_port_that_stops_leaves_the_port_that_was_opened_after_it() {
    let link = InMemoryLink::new();
    let (mut old, mut new) = (link.node_port(), link.node_port());
    let _old = old.start().await.unwrap();
    let mut received = new.start().await.unwrap();
    old.stop().await.unwrap();
    link.hand_to_node(Bytes::from_static(b"a frame"));
    assert!(received.recv().await.is_some());
    assert!(!new.closed_on_purpose());
}
