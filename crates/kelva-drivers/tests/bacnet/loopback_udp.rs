//! The driver on a real UDP port of this machine, in real time.

use std::net::Ipv4Addr;
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_bench_device::{DeviceOptions, SimulatedDevice};
use kelva_drivers::bacnet::{DeviceSettings, IpPort, Limits, start};
use kelva_drivers::contract::{DownReason, StationAddress, Update, Updates, Value, Via};
use tokio::time::timeout;

use crate::support::{READ, device_id, settings, sources};

/// The next `count` updates. They come within a few seconds or the test fails.
async fn next(updates: &mut Updates, count: usize) -> Vec<Update> {
    let mut found = Vec::new();
    while found.len() < count {
        let next = timeout(Duration::from_secs(20), updates.next()).await;
        found.push(next.unwrap().unwrap());
    }
    found
}

#[tokio::test]
async fn a_device_on_udp_is_read_lost_and_read_again() {
    let device = SimulatedDevice::start_on_loopback_udp(DeviceOptions::default())
        .await
        .unwrap();
    let loopback = Ipv4Addr::LOCALHOST;
    let port = IpPort {
        interface: loopback,
        port: 0,
        broadcast: loopback,
    };
    let limits = Limits {
        poll_interval: Duration::from_secs(1),
        request_timeout: Duration::from_millis(200),
        misses_before_offline: 1,
        longest_probe_wait: Duration::from_secs(1),
        ..Limits::default()
    };
    let mut settings = settings(limits);
    settings.device = DeviceSettings {
        id: device_id(),
        instance: DeviceOptions::default().instance,
        address: StationAddress::Ip(device.udp_address().unwrap()),
    };
    let driver = start(port, settings, Clock::system()).unwrap();
    let mut updates = driver.read.watch(sources(&READ)).unwrap();

    let first = next(&mut updates, 3).await;
    let Update::Sample(air) = &first[0] else {
        panic!("{first:?}");
    };
    assert_eq!(air.value, Ok(Value::Number(13.0)));
    assert_eq!(air.via, Via::FirstRead);

    device.stop_answering();
    loop {
        if let Update::Down(down) = &next(&mut updates, 1).await[0] {
            assert_eq!(down.reason, DownReason::NoAnswer { missed: 1 });
            break;
        }
    }
    device.resume_answering();
    loop {
        if let Update::Sample(sample) = &next(&mut updates, 1).await[0] {
            assert_eq!(sample.via, Via::FirstRead);
            break;
        }
    }
    driver.task.stop().await;
}
