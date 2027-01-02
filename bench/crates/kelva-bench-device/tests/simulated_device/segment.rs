//! Several devices on one in-memory link, asked by one client.

use std::net::SocketAddrV4;
use std::time::Duration;

use bacnet_client::client::{BACnetClient, Broadcast};
use bacnet_types::enums::{ObjectType, PropertyIdentifier};
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_device::{DeviceOptions, InMemoryLink, NodePort, SimulatedDevice};

use crate::support::{Client, REQUEST_TIMEOUT, client_config, went_unanswered};

/// The address of the station `number`. The first place of a link is that of number 2.
fn at(number: u8) -> SocketAddrV4 {
    SocketAddrV4::new([127, 0, 0, number].into(), 47808)
}

fn mac(number: u8) -> Vec<u8> {
    vec![127, 0, 0, number, 0xBA, 0xC0]
}

async fn join(link: &InMemoryLink, number: u8, instance: u32) -> SimulatedDevice {
    let options = DeviceOptions {
        instance,
        clock: None,
    };
    let started = SimulatedDevice::start_at(link, at(number), options);
    started.await.unwrap()
}

async fn client_on(link: &InMemoryLink) -> Client<NodePort> {
    let started = BACnetClient::start(client_config(REQUEST_TIMEOUT), link.node_port());
    Client {
        bacnet: started.await.unwrap(),
        device_mac: Vec::new(),
    }
}

/// Which device answers at the address of `number`, or `None` when nobody does in time.
async fn who_is_at(client: &mut Client<NodePort>, number: u8) -> Option<u32> {
    client.device_mac = mac(number);
    // The instance by which a device answers that is asked who it is.
    let anyone = ObjectIdentifier::new(ObjectType::DEVICE, 4_194_303).unwrap();
    let name = PropertyIdentifier::OBJECT_IDENTIFIER;
    match client.read_all(anyone, name).await {
        Ok(values) => {
            let [PropertyValue::ObjectIdentifier(device)] = values[..] else {
                panic!("{values:?}");
            };
            Some(device.instance_number())
        }
        unanswered => {
            assert!(went_unanswered(&unanswered), "{unanswered:?}");
            None
        }
    }
}

/// Which devices answer at the addresses 3, 4, 5 and 6.
async fn who_is_there(client: &mut Client<NodePort>) -> [Option<u32>; 4] {
    let mut there = [None; 4];
    for (number, device) in (3..).zip(&mut there) {
        *device = who_is_at(client, number).await;
    }
    there
}

/// The devices that a fresh client hears of after one broadcast Who-Is, each with the address that it answers from.
async fn who_answers_all(link: &InMemoryLink) -> Result<Vec<(Vec<u8>, u32)>, Error> {
    let client = client_on(link).await.bacnet;
    client.who_is(Broadcast::Local, None).await?;
    tokio::time::sleep(REQUEST_TIMEOUT).await;
    let found = client.discovered_devices().await.into_iter();
    let found = found.map(|device| {
        let instance = device.object_identifier.instance_number();
        (device.mac_address.to_vec(), instance)
    });
    let mut found: Vec<_> = found.collect();
    found.sort();
    Ok(found)
}

#[tokio::test(start_paused = true)]
async fn each_of_three_devices_answers_for_itself_and_one_that_is_cut_off_is_silent_alone() {
    let link = InMemoryLink::new();
    let _first = join(&link, 3, 1003).await;
    let second = join(&link, 4, 1004).await;
    let _third = join(&link, 5, 1005).await;
    let mut client = client_on(&link).await;
    let all = [Some(1003), Some(1004), Some(1005), None];
    assert_eq!(who_is_there(&mut client).await, all);
    let answers = |numbers: &[u8]| -> Vec<_> {
        let answer = |number: &u8| (mac(*number), 1000 + u32::from(*number));
        numbers.iter().map(answer).collect()
    };
    assert_eq!(who_answers_all(&link).await.unwrap(), answers(&[3, 4, 5]));

    second.stop_answering();
    let mut client = client_on(&link).await;
    let without = [Some(1003), None, Some(1005), None];
    assert_eq!(who_is_there(&mut client).await, without);
    assert_eq!(who_answers_all(&link).await.unwrap(), answers(&[3, 5]));

    second.resume_answering();
    let mut client = client_on(&link).await;
    assert_eq!(who_is_there(&mut client).await, all);
    assert_eq!(who_answers_all(&link).await.unwrap(), answers(&[3, 4, 5]));
}

#[tokio::test(start_paused = true)]
async fn a_device_takes_the_place_at_an_address_and_one_that_moves_is_found_at_the_new_one_alone() {
    let link = InMemoryLink::new();
    let _first = join(&link, 3, 1003).await;
    let _second = join(&link, 4, 1004).await;
    let _third = join(&link, 5, 1005).await;
    let _fourth = join(&link, 4, 1006).await;
    let mut client = client_on(&link).await;
    let taken = [Some(1003), Some(1006), Some(1005), None];
    assert_eq!(who_is_there(&mut client).await, taken);

    assert!(link.move_device_from(at(3), at(6)));
    let moved = [None, Some(1006), Some(1005), Some(1003)];
    assert_eq!(who_is_there(&mut client).await, moved);
    // A move to the address where it is changes nothing, and neither does one of nobody.
    assert!(link.move_device_from(at(6), at(6)));
    assert!(!link.move_device_from(at(3), at(5)));
    assert_eq!(who_is_there(&mut client).await, moved);

    // A taken address is taken over by a move too.
    assert!(link.move_device_from(at(6), at(5)));
    let over = [None, Some(1006), Some(1003), None];
    assert_eq!(who_is_there(&mut client).await, over);
}

/// The second takes long for its answer, and another device has its place by then.
#[tokio::test(start_paused = true)]
async fn an_answer_that_was_on_its_way_arrives_after_another_device_took_the_place() {
    let link = InMemoryLink::new();
    let old = join(&link, 3, 1003).await;
    old.answer_after(Duration::from_secs(1));
    let mut client = client_on(&link).await;
    let (answer, _new) = tokio::join!(who_is_at(&mut client, 3), async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        join(&link, 3, 1004).await
    });
    assert_eq!(answer, Some(1003));
    assert_eq!(who_is_at(&mut client, 3).await, Some(1004));
}

#[tokio::test(start_paused = true)]
async fn the_first_place_stays_empty_beside_devices_that_joined_by_their_address() {
    let link = InMemoryLink::new();
    let _beside = join(&link, 3, 1003).await;
    assert_eq!(link.device_address(), at(2));
    let mut client = client_on(&link).await;
    assert_eq!(who_is_at(&mut client, 2).await, None);
    assert_eq!(who_is_at(&mut client, 3).await, Some(1003));

    // It moves without a device, and the one that starts there comes beside the other.
    link.move_device(at(4));
    assert_eq!(link.device_address(), at(4));
    let first = SimulatedDevice::start_on(&link, DeviceOptions::default());
    let first = first.await.unwrap();
    assert_eq!(
        who_is_there(&mut client).await,
        [Some(1003), Some(1001), None, None]
    );
    // It moves with its device, and a move of the device by address leaves it behind.
    link.move_device(at(5));
    assert!(link.move_device_from(at(5), at(6)));
    assert_eq!(link.device_address(), at(5));
    assert_eq!(
        who_is_there(&mut client).await,
        [Some(1003), None, None, Some(1001)]
    );
    assert_eq!(first.mac(), InMemoryLink::DEVICE_MAC);
}

/// A test that moves a device knows the new address, because it gave it.
#[tokio::test(start_paused = true)]
async fn what_a_device_gives_as_its_own_address_does_not_follow_a_move() {
    let link = InMemoryLink::new();
    let device = join(&link, 3, 1003).await;
    assert!(link.move_device_from(at(3), at(4)));
    assert_eq!(device.mac(), mac(3));
    assert_eq!(device.udp_address(), Some(at(3)));
}
