//! What the log says of the parts while a node runs.

use std::io;
use std::sync::atomic::{AtomicU32, Ordering};

use kelva_bench_device::{DeviceOptions, SimulatedDevice};
use kelva_drivers::bacnet::start_on;
use kelva_drivers::contract::LastError;
use tokio::sync::watch;
use tokio::time::timeout;

use super::building::{Building, DEVICE, Log, Running, SECOND};
use crate::node::Why;
use crate::node::health::tell_device;

impl Running {
    /// Lets the node run for a while.
    pub async fn run_for(&mut self, seconds: u32) {
        let why = timeout(seconds * SECOND, self.node.until_it_is_to_stop()).await;
        assert!(why.is_err(), "{why:?}");
    }

    async fn end(self) {
        self.ask.send_replace(true);
        let Self { mut node, .. } = self;
        assert_eq!(node.until_it_is_to_stop().await, Why::Asked);
        let _ = node.stop().await;
    }
}

/// The node reads three points each five seconds, and runs the rule as often.
#[tokio::test(start_paused = true)]
async fn an_hour_in_which_nothing_changes_has_one_line_for_each_part() {
    let log = Log::new();
    let (_building, mut node) = Building::with_node().await;
    node.run_for(3600).await;
    let samples = node.node.health().values.samples;
    assert!(samples > 2000, "{samples}");
    for part in ["network", "device", "values", "ledger"] {
        let told = log.with(&format!("INFO {part} "));
        assert_eq!(told.len(), 1, "{told:?}");
    }
    // The clock of this test goes faster than the scan thread can, so its frames fall silent now and then. There is
    // a line when they do and one when they come, and none in between.
    let mut told = log.with(" fault rule ");
    let lines = told.len();
    told.dedup();
    assert_eq!(told.len(), lines, "{told:?}");
    node.end().await;
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_lost_and_comes_back_has_a_line_each_time() {
    let log = Log::new();
    let (building, mut node) = Building::with_node().await;
    node.run_for(10).await;
    assert_eq!(log.with("device ").len(), 1);

    building.device.stop_answering();
    node.run_for(600).await;
    let device = format!("state=\"offline\" identity=\"{DEVICE}\" points=3 points_down=3");
    let told = log.with(&device);
    assert_eq!(told.len(), 1, "{:?}", log.with("device"));
    assert!(told[0].starts_with("WARN") && told[0].contains("error="));
    assert_eq!(log.with("network id").len(), 2, "{:?}", log.with("network"));
    assert_eq!(log.with("state=\"degraded\"").len(), 1);

    building.device.resume_answering();
    node.run_for(600).await;
    let last = log.with("device id").pop().unwrap();
    assert!(
        last.starts_with("INFO") && last.contains("state=\"online\""),
        "{last}"
    );
    let last = log.with("network id").pop().unwrap();
    assert!(
        last.starts_with("INFO") && last.contains("state=\"up\""),
        "{last}"
    );
    node.end().await;
}

#[tokio::test(start_paused = true)]
async fn another_device_in_the_place_of_the_configured_one_is_named() {
    let log = Log::new();
    let (mut building, mut node) = Building::with_node().await;
    node.run_for(10).await;
    let other = DeviceOptions {
        instance: 77,
        clock: None,
    };
    building.device.stop_answering();
    let other = SimulatedDevice::start_on(&building.link, other).await;
    let first = std::mem::replace(&mut building.device, other.unwrap());
    first.stop().await.unwrap();
    node.run_for(600).await;
    // It is found out first that it is another one, and then which one it is.
    let told = log.with("state=\"replaced\"");
    let names = format!("identity=\"{DEVICE}\" points=3 points_down=3");
    let [found, named] = &*told else {
        panic!("{told:?}");
    };
    assert!(
        found.starts_with("WARN") && found.contains(&names),
        "{found}"
    );
    assert!(
        named.contains("replacements=1 replaced_by=\"77\""),
        "{named}"
    );
    node.end().await;
}

/// The two parts that store each say so, and the node goes on.
#[tokio::test(start_paused = true)]
async fn a_store_that_is_gone_has_a_line_for_each_part_that_stores() {
    let log = Log::new();
    let (building, mut node) = Building::with_node().await;
    node.run_for(10).await;
    building.take_store_away();
    let words = ["storage=\"file is gone\"", "the ledger cannot store"];
    // The recorder is a thread, which waits in real time.
    let end = std::time::Instant::now() + 30 * SECOND;
    while words.iter().any(|words| log.with(words).is_empty()) {
        assert!(std::time::Instant::now() < end, "{:?}", log.with("ERROR"));
        std::thread::sleep(SECOND / 1000);
        node.run_for(5).await;
    }
    for words in words {
        assert!(log.with(words)[0].starts_with("ERROR"));
    }
    node.end().await;
}

/// The node waits for its network. An interface can come up later than the node does.
#[tokio::test(start_paused = true)]
async fn a_link_that_does_not_open_has_a_line_and_the_node_runs() {
    let log = Log::new();
    let building = Building::new().await;
    let link = building.link.clone();
    let tries = AtomicU32::new(0);
    let connect = move |settings, clock| {
        start_on(settings, clock, move || {
            if tries.fetch_add(1, Ordering::Relaxed) < 2 {
                return Err(io::Error::from(io::ErrorKind::AddrNotAvailable).into());
            }
            Ok(link.node_port())
        })
    };
    let (ask, asked) = watch::channel(false);
    let node = building.start_with("first", connect, ask, asked).await;
    let mut node = node.unwrap();
    node.run_for(600).await;
    let told = log.with("state=\"down\"");
    assert!(!told.is_empty(), "{:?}", log.with("network"));
    assert!(
        told[0].starts_with("WARN") && told[0].contains("failure=\"the link\""),
        "{told:?}"
    );
    node.until_it_has_read().await;
    let last = log.with("network id").pop().unwrap();
    assert!(last.contains("state=\"up\""), "{last}");
    node.end().await;
}

/// A device can put anything into the text of an error.
#[tokio::test(start_paused = true)]
async fn a_text_of_a_device_cannot_write_a_line_of_its_own_or_move_the_cursor() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    let mut device = node.node.health().network.devices.remove(0);
    device.points_down = 1;
    device.last_error = Some(LastError {
        at: building.clock.clock().now(),
        text: "bad\nERROR the node has stopped\r\u{1b}[2J\u{9b}2J\u{202e}".to_owned(),
    });
    let before = log.with("").len();
    tell_device(&device);
    let lines = log.with("").split_off(before);
    let [line] = &*lines else {
        panic!("{lines:?}");
    };
    assert!(line.contains("error=\"bad\\nERROR the node"), "{line}");
    let is_harmless = |it: char| !it.is_control() && it != '\u{202e}';
    assert!(line.chars().all(is_harmless), "{line:?}");
    node.end().await;
}
