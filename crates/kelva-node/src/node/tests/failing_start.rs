//! A core part that ends while the node starts. The claims from before are in the ledger by then, and a stop in order could
//! release them.

use std::time::Duration;

use kelva_base::id::{DeviceId, PointId};
use kelva_base::supervision::Calls;
use kelva_base::supervision::faults::Fault;
use kelva_drivers::contract::{
    Driver, Levels, NotSent, Pending, ReleaseOrder, Report, StationAddress, Value, WriteBlocked,
    WriteHalf, WriteOrder, WritePlace,
};
use tokio::select;
use tokio::sync::watch;
use tokio::time::sleep;

use super::building::{Building, SECOND, until};
use super::failing::assert_the_next_start_goes_on;
use super::watching::take_away;
use crate::node::{CoreFault, Ended, Node, NotStarted, Part, StartFailed, give_up};

/// The write half of a driver that panics in every call.
struct Broken;

impl WriteHalf for Broken {
    fn may_write(&self, _: DeviceId) -> Result<(), WriteBlocked> {
        panic!("a bug")
    }

    fn may_release(&self, _: &WritePlace) -> Result<(), WriteBlocked> {
        panic!("a bug")
    }

    fn losses(&self, _: DeviceId) -> u64 {
        panic!("a bug")
    }

    fn in_flight(&self) -> Duration {
        panic!("a bug")
    }

    fn calls(&self) -> Calls {
        panic!("a bug")
    }

    fn place_of(&self, _: PointId) -> Result<WritePlace, NotSent> {
        panic!("a bug")
    }

    fn place_named(&self, _: &str) -> Result<WritePlace, NotSent> {
        panic!("a bug")
    }

    fn address_of(&self, _: DeviceId) -> Option<StationAddress> {
        panic!("a bug")
    }

    fn as_sent(&self, _: PointId, _: &Value) -> Result<Value, NotSent> {
        panic!("a bug")
    }

    fn apply(&self, _: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        panic!("a bug")
    }

    fn release(&self, _: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        panic!("a bug")
    }

    fn inspect(&self, _: WritePlace) -> Pending<'static, Result<Levels, NotSent>> {
        panic!("a bug")
    }
}

/// Runs a start that fails until the supervisor ends the process for `part`. The next start has the claim from before.
async fn ends_the_process(
    building: &Building,
    part: Part,
    start: impl Future<Output = NotStarted>,
    claim: &str,
) {
    let ends = until("the process ends", || building.exits.has_one());
    select! {
        biased;
        not_started = start => panic!("it was stopped in order: {not_started:?}"),
        () = ends => {}
    }
    assert_eq!(building.exits.take(), [CoreFault::Ended(part)]);
    // What the disk is at ends by itself.
    sleep(SECOND).await;
    assert_the_next_start_goes_on(building, claim).await;
}

/// It does so when it opens its ledger.
#[tokio::test(start_paused = true)]
async fn a_command_authority_that_panics_in_the_start_ends_the_process_and_the_claims_from_before_are_kept()
 {
    let (building, node) = Building::with_node().await;
    let claim = node.turn_on_the_fan().await;
    node.crash().await;
    let (ask, asked) = watch::channel(false);
    let connects = building.connect();
    let connect = move |port, settings, clock, heartbeat| {
        let driver = connects(port, settings, clock, heartbeat)?;
        Ok(Driver {
            write: Box::new(Broken),
            ..driver
        })
    };
    let start = async {
        let started = building.start_with("first", connect, ask, asked).await;
        started.err().unwrap()
    };
    ends_the_process(&building, Part::Commands, start, &claim).await;
}

/// The start hands the rule to the scan thread, and that one has died before. Command authority runs by then, with every
/// claim from before.
#[tokio::test(start_paused = true)]
async fn a_start_that_finds_its_scan_thread_dead_ends_the_process_and_releases_nothing() {
    let (building, mut running) = Building::with_node().await;
    let claim = running.turn_on_the_fan().await;
    let panics = Some(Fault::Panic);
    take_away(Part::Scan, panics, &building, &mut running.node.parts).await;
    let Node {
        parts, mut asked, ..
    } = running.node;
    let why = StartFailed::Ended(Ended {
        part: Part::Scan,
        cause: "the scan thread died of a panic".to_owned(),
    });
    let start = give_up(why, parts, &mut asked);
    ends_the_process(&building, Part::Scan, start, &claim).await;
}
