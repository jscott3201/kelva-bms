//! A device that is exchanged while a write is under way, on real threads: here the order of two things that
//! happen at once is different every time.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use bacnet_transport::port::{ReceivedNpdu, TransportPort};
use bacnet_types::data_link::DataLink;
use bacnet_types::enums::ConfirmedServiceChoice;
use bacnet_types::error::Error;
use bytes::Bytes;
use kelva_base::clock::Clock;
use kelva_base::supervision::Heartbeat;
use kelva_bench_device::{DeviceOptions, InMemoryLink, NodePort, SimulatedDevice};
use kelva_drivers::bacnet::{Limits, start_on};
use kelva_drivers::contract::{DeviceUnit, Driver, Value, WriteOrder};
use tokio::sync::mpsc;

use crate::orders::{SETPOINT, claim};
use crate::support::{INSTANCE, confirmed, device_id, inputs, point, settings, source};

/// The encoded name of the device, and of the one that takes its place: their last octets.
const NAME: [u8; 5] = [0xC4, 0x02, 0x00, 0x03, 0xE9];
const OTHER: u8 = 0xEA;

/// The encoded name of the property that holds the slots.
const PRIORITY_ARRAY: [u8; 2] = [0x09, 87];

/// When the device is exchanged, and what was sent after the node could know it.
#[derive(Default)]
struct Exchange {
    /// The node asked for the slots. The answer to that is the last of the right device.
    slots_asked: AtomicBool,
    exchanged: AtomicBool,
    /// The node was handed an answer that the other device gave in its own name.
    told: AtomicBool,
    writes_after_told: AtomicU32,
}

struct Port {
    port: NodePort,
    exchange: Arc<Exchange>,
}

impl TransportPort for Port {
    async fn start(&mut self) -> Result<mpsc::Receiver<ReceivedNpdu>, Error> {
        let mut from_link = self.port.start().await?;
        let (to_node, node) = mpsc::channel(256);
        let exchange = Arc::clone(&self.exchange);
        tokio::spawn(async move {
            while let Some(frame) = from_link.recv().await {
                let mut npdu = frame.npdu.to_vec();
                if exchange.exchanged.load(Ordering::SeqCst) {
                    let name = npdu.windows(NAME.len()).position(|part| part == NAME);
                    if let Some(at) = name {
                        npdu[at + NAME.len() - 1] = OTHER;
                        exchange.told.store(true, Ordering::SeqCst);
                    }
                } else if exchange.slots_asked.load(Ordering::SeqCst) {
                    exchange.exchanged.store(true, Ordering::SeqCst);
                }
                let mac = frame.source_mac.clone();
                let frame = ReceivedNpdu::unverified(Bytes::from(npdu), mac, false, vec![], None);
                if to_node.send(frame).await.is_err() {
                    return;
                }
            }
        });
        Ok(node)
    }

    async fn stop(&self) -> Result<(), Error> {
        self.port.stop().await
    }

    fn abort(&self) {
        self.port.abort();
    }

    fn closed_on_purpose(&self) -> bool {
        self.port.closed_on_purpose()
    }

    async fn send_unicast(&self, npdu: &[u8], mac: &[u8]) -> Result<(), Error> {
        if let Some((service, request)) = confirmed(Bytes::copy_from_slice(npdu)) {
            let exchange = &self.exchange;
            if service == ConfirmedServiceChoice::WRITE_PROPERTY {
                let told = exchange.told.load(Ordering::SeqCst);
                let writes = &exchange.writes_after_told;
                writes.fetch_add(told.into(), Ordering::SeqCst);
            } else if request.windows(2).any(|part| part == PRIORITY_ARRAY) {
                exchange.slots_asked.store(true, Ordering::SeqCst);
            }
        }
        self.port.send_unicast(npdu, mac).await
    }

    async fn send_broadcast(&self, npdu: &[u8]) -> Result<(), Error> {
        self.port.send_broadcast(npdu).await
    }

    fn data_link(&self) -> Option<DataLink> {
        self.port.data_link()
    }

    fn local_mac(&self) -> &[u8] {
        self.port.local_mac()
    }

    fn local_receive_apdu_capacity(&self) -> u16 {
        self.port.local_receive_apdu_capacity()
    }
}

/// One write among regular reads that follow each other without a pause. Gives the number of writes that
/// left the node after it was handed the other device's answer.
async fn writes_after_the_answer_of_another_device() -> u32 {
    let link = InMemoryLink::new();
    let options = DeviceOptions {
        instance: INSTANCE,
        clock: None,
    };
    let device = SimulatedDevice::start_on(&link, options).await.unwrap();
    device.answer_after(Duration::from_millis(5));
    let exchange = Arc::new(Exchange::default());
    let limits = Limits {
        requests_per_second: 1_000,
        ..Limits::default()
    };
    let (port, shared) = (link.clone(), Arc::clone(&exchange));
    let Driver {
        read, write, task, ..
    } = start_on(
        settings(limits),
        Clock::system(),
        Heartbeat::default(),
        move || {
            Ok(Port {
                port: port.node_port(),
                exchange: Arc::clone(&shared),
            })
        },
    )
    .unwrap();
    let mut points = vec![source(200, SETPOINT.object())];
    points.extend(inputs(100));
    let _updates = read.watch(points).unwrap();
    while write.may_write(device_id()).is_err() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let now = Clock::system().now().monotonic();
    let order = WriteOrder {
        claim: claim(),
        point: point(200),
        place: write.place_of(point(200)).unwrap(),
        value: Value::Number(21.0),
        unit: Some(DeviceUnit::Bacnet(62)),
        level: Some(8),
        ours: Vec::new(),
        deadline: now.saturating_add(Duration::from_secs(60)),
    };
    let _ = write.apply(order).await;
    task.stop().await;
    exchange.writes_after_told.load(Ordering::SeqCst)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_write_leaves_once_the_node_was_handed_the_answer_of_another_device() {
    for _ in 0..8 {
        let runs = (0..8).map(|_| tokio::spawn(writes_after_the_answer_of_another_device()));
        let runs: Vec<_> = runs.collect();
        for run in runs {
            assert_eq!(run.await.unwrap(), 0);
        }
    }
}

/// The driver's client asks it when nothing more comes through.
#[tokio::test]
async fn a_port_that_was_stopped_says_so() {
    let mut port = Port {
        port: InMemoryLink::new().node_port(),
        exchange: Arc::default(),
    };
    let _received = port.start().await.unwrap();
    assert!(!port.closed_on_purpose());
    port.stop().await.unwrap();
    assert!(port.closed_on_purpose());
}
