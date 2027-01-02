//! The driver on a real UDP port of this machine, in real time.

use std::net::{Ipv4Addr, UdpSocket};
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::supervision::Heartbeat;
use kelva_bench_device::{DeviceOptions, SimulatedDevice};
use kelva_drivers::bacnet::{DeviceSettings, IpPort, Limits, NetworkSettings, start};
use kelva_drivers::contract::{
    Asker, CallError, Covers, Down, DownReason, NetworkState, Operation, Outcome, Sample,
    ScanScope, Service, StationAddress, Update, Updates, Value, Via,
};
use tokio::time::{sleep, timeout};

use crate::support::{READ, device_id, person, point, settings, sources};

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

/// Waits until `is_so`, for at most a minute.
async fn until(is_so: impl Fn() -> bool) {
    let waits = async {
        while !is_so() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(60), waits).await.unwrap();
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

/// A simulated device on a UDP port, and the settings of a network with it.
async fn device(limits: Limits) -> (SimulatedDevice, NetworkSettings) {
    let device = SimulatedDevice::start_on_free_loopback_udp_port(DeviceOptions::default())
        .await
        .unwrap();
    let mut settings = settings(limits);
    settings.device = DeviceSettings {
        id: device_id(),
        instance: DeviceOptions::default().instance,
        address: StationAddress::Ip(device.udp_address().unwrap()),
    };
    (device, settings)
}

/// A port for the driver that is free now, so that it opens the same one each time.
fn free_port() -> IpPort {
    let loopback = Ipv4Addr::LOCALHOST;
    let free = UdpSocket::bind((loopback, 0)).unwrap();
    IpPort {
        interface: loopback,
        port: free.local_addr().unwrap().port(),
        broadcast: loopback,
    }
}

#[tokio::test]
async fn a_device_on_udp_is_read_lost_and_read_again() {
    let limits = Limits {
        poll_interval: Duration::from_secs(1),
        request_timeout: Duration::from_secs(1),
        misses_before_offline: 2,
        longest_probe_wait: Duration::from_secs(2),
        ..Limits::default()
    };
    let (device, settings) = device(limits).await;
    let driver = start(free_port(), settings, Clock::system(), Heartbeat::default()).unwrap();
    let mut updates = driver.read.watch(sources(&READ)).unwrap();

    let air = next(&mut updates, first_read).await;
    assert_eq!(air.value, Ok(Value::Number(13.0)));

    device.stop_answering();
    let lost = next(&mut updates, down).await;
    assert_eq!(lost.reason, DownReason::NoAnswer { missed: 2 });
    // The link is closed and opened on the same port while the device is silent.
    until(|| driver.read.health().reopened > 0).await;
    device.resume_answering();
    let again = next(&mut updates, first_read).await;
    assert_eq!(again.value, Ok(Value::Number(13.0)));
    let health = driver.read.health();
    assert_eq!((health.restarts, health.last_failure), (0, None));
    driver.task.stop().await;
}

#[tokio::test]
async fn a_new_driver_opens_the_port_of_one_that_ended_while_a_call_of_it_is_kept() {
    for is_dropped in [true, false] {
        // Reading one thing in each second, an inventory takes about a minute.
        let limits = Limits {
            requests_per_second: 1,
            ..Limits::default()
        };
        let (device, settings) = device(limits).await;
        device.refuse_multiple();
        let port = free_port();
        let first = start(
            port,
            settings.clone(),
            Clock::system(),
            Heartbeat::default(),
        )
        .unwrap();
        until(|| first.read.health().state == NetworkState::Up).await;
        let mut kept = first.read.inventory(device_id(), person());
        let begun = timeout(Duration::from_secs(1), &mut kept).await;
        assert!(begun.is_err(), "{begun:?}");
        let is_free = || UdpSocket::bind((port.interface, port.port)).is_ok();
        assert!(!is_free());

        if is_dropped {
            drop(first.task);
            let released = timeout(Duration::from_secs(10), until(is_free));
            assert!(released.await.is_ok(), "the port is still taken");
        } else {
            first.task.stop().await;
            assert!(is_free());
        }
        device.answer_truly();
        let second = start(port, settings, Clock::system(), Heartbeat::default()).unwrap();
        let mut updates = second.read.watch(sources(&READ)).unwrap();
        let air = next(&mut updates, first_read).await;
        assert_eq!(air.value, Ok(Value::Number(13.0)));
        assert_eq!(second.read.health().restarts, 0, "{is_dropped}");
        assert_eq!(kept.await, Err(CallError::NotRunning));
        second.task.stop().await;
    }
}

/// On this kind of link the first scan asks for the number of the network too. Its record belongs to the scan, whose
/// own record does not count it. The broadcast address here is this machine's own.
#[tokio::test]
async fn the_question_for_the_number_of_the_network_has_a_record_of_its_own() {
    let limits = Limits {
        scan_wait: Duration::from_secs(1),
        ..Limits::default()
    };
    let (_device, settings) = device(limits).await;
    let driver = start(free_port(), settings, Clock::system(), Heartbeat::default()).unwrap();
    until(|| driver.read.health().state == NetworkState::Up).await;
    for of_the_network in [1, 0] {
        let before = driver.diagnose.exchanges(None, usize::MAX);
        let last = before.records.last().map(|one| one.id);
        let scope = ScanScope::BacnetInstances(7..=7);
        driver.read.scan(scope, person()).await.unwrap();
        let mut records = driver.diagnose.exchanges(last, usize::MAX).records;
        let scan = records.pop().unwrap();
        let Covers::Call { call, requests, .. } = scan.covers else {
            panic!("{scan:?}");
        };
        assert_eq!(requests, 1);
        let by = Asker::Call(call);
        for one in &records {
            assert_eq!(
                (one.covers, one.outcome),
                (Covers::Request { by }, Outcome::Sent)
            );
            assert_eq!(
                (one.cause, one.operation),
                (person(), Some(Operation::Scan))
            );
        }
        let services = records.iter().map(|one| one.wire.service.unwrap());
        let (network, who_is): (Vec<_>, Vec<_>) =
            services.partition(|service| matches!(service, Service::Network(_)));
        assert_eq!((network.len(), who_is.len()), (of_the_network, 1));
    }
    driver.task.stop().await;
}
