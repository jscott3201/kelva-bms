//! The driver on a real UDP port of this machine, in real time.

use std::net::{Ipv4Addr, UdpSocket};
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_bench_device::{DeviceOptions, SimulatedDevice};
use kelva_drivers::bacnet::{DeviceSettings, IpPort, Limits, start};
use kelva_drivers::contract::{
    Down, DownReason, Sample, StationAddress, Update, Updates, Value, Via,
};
use tokio::time::{sleep, timeout};

use crate::support::{READ, device_id, point, settings, sources};

/// The next update that is wanted, however many others come before it: a machine under load can miss
/// an answer. It comes within a minute or the test fails.
async fn next<V>(updates: &mut Updates, wanted: impl Fn(Update) -> Option<V>) -> V {
    let found = async {
        loop {
            if let Some(found) = wanted(updates.next().await.unwrap()) {
                return found;
            }
        }
    };
    timeout(Duration::from_secs(60), found).await.unwrap()
}

/// The first read of the temperature after the collection began or the point was down.
fn first_read(update: Update) -> Option<Sample> {
    match update {
        Update::Sample(sample) if sample.point == point(1) && sample.via == Via::FirstRead => {
            Some(sample)
        }
        _ => None,
    }
}

fn down(update: Update) -> Option<Down> {
    match update {
        Update::Down(down) => Some(down),
        Update::Sample(_) => None,
    }
}

#[tokio::test]
async fn a_device_on_udp_is_read_lost_and_read_again() {
    let device = SimulatedDevice::start_on_loopback_udp(DeviceOptions::default())
        .await
        .unwrap();
    let loopback = Ipv4Addr::LOCALHOST;
    // A port that is free now, so that the driver opens the same one each time.
    let free = UdpSocket::bind((loopback, 0)).unwrap();
    let port = IpPort {
        interface: loopback,
        port: free.local_addr().unwrap().port(),
        broadcast: loopback,
    };
    let limits = Limits {
        poll_interval: Duration::from_secs(1),
        request_timeout: Duration::from_secs(1),
        misses_before_offline: 2,
        longest_probe_wait: Duration::from_secs(2),
        ..Limits::default()
    };
    let mut settings = settings(limits);
    settings.device = DeviceSettings {
        id: device_id(),
        instance: DeviceOptions::default().instance,
        address: StationAddress::Ip(device.udp_address().unwrap()),
    };
    drop(free);
    let driver = start(port, settings, Clock::system()).unwrap();
    let mut updates = driver.read.watch(sources(&READ)).unwrap();

    let air = next(&mut updates, first_read).await;
    assert_eq!(air.value, Ok(Value::Number(13.0)));

    device.stop_answering();
    let lost = next(&mut updates, down).await;
    assert_eq!(lost.reason, DownReason::NoAnswer { missed: 2 });
    // The link is closed and opened on the same port while the device is silent.
    let reopened = async {
        while driver.read.health().reopened == 0 {
            sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(Duration::from_secs(60), reopened).await.unwrap();
    device.resume_answering();
    let again = next(&mut updates, first_read).await;
    assert_eq!(again.value, Ok(Value::Number(13.0)));
    let health = driver.read.health();
    assert_eq!((health.restarts, health.last_failure), (0, None));
    driver.task.stop().await;
}
