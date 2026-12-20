//! A station that announces itself without a pause, which anyone on the network can do.

use std::sync::Arc;
use std::time::Duration;

use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{CallError, Cause, DeviceIdentity, FoundDevice, ScanScope};
use tokio::task::JoinHandle;

use crate::support::{Bench, INSTANCE, i_am};

/// The station beside the configured device that does it.
const NEIGHBOUR: [u8; 6] = [192, 0, 2, 3, 0xBA, 0xC0];

const TICK: Duration = Duration::from_millis(10);

/// Lets `time` pass with announcements of the neighbour in all of it: in every tick more than the stack
/// keeps for a scan, and fewer than the link holds.
async fn flood(bench: &Bench, time: Duration) {
    let announced = i_am(7, 1476, None);
    let mut left = time;
    while !left.is_zero() {
        for _ in 0..200 {
            bench.link.hand_to_node_from(NEIGHBOUR, announced.clone());
        }
        bench.clock.advance(TICK);
        // The machine is never idle, so the paused clock does not go on by itself.
        tokio::time::advance(TICK).await;
        left -= TICK;
    }
}

type Scan = JoinHandle<Result<Vec<FoundDevice>, CallError>>;

fn scan(bench: &Bench) -> Scan {
    let read = Arc::clone(&bench.read);
    let everything = ScanScope::BacnetInstances(0..=4_194_302);
    tokio::spawn(async move { read.scan(everything, Cause::Collection).await })
}

async fn has_found_the_device(scan: Scan) -> bool {
    let found = scan.await.unwrap().unwrap();
    let device = Some(DeviceIdentity::Bacnet(INSTANCE));
    found.iter().any(|found| found.identity == device)
}

#[tokio::test(start_paused = true)]
async fn a_scan_under_a_flood_of_announcements_ends_after_its_limit_and_the_next_gets_its_turn() {
    let (bench, _device) = Bench::with_device().await;
    flood(&bench, 10 * TICK).await;
    let asked = || bench.link.sent_by_node().len();
    let before = asked();
    // Two calls for one cause, so that the second waits until the first is over.
    let (first, next) = (scan(&bench), scan(&bench));
    let limit = Limits::default().scan_wait;
    flood(&bench, limit - 10 * TICK).await;
    assert_eq!(asked() - before, 1);
    assert!(!first.is_finished());
    flood(&bench, 20 * TICK).await;
    assert!(first.is_finished());
    assert_eq!(asked() - before, 2);
    assert!(!next.is_finished());
    flood(&bench, limit).await;
    assert!(next.is_finished());
    assert!(has_found_the_device(first).await);
    assert!(has_found_the_device(next).await);
}
