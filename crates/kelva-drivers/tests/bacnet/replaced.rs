//! Another device in the place of the one that was configured, and what may be written then.

use std::time::UNIX_EPOCH;

use bacnet_encoding::npdu::NpduAddress;
use kelva_base::id::DeviceId;
use kelva_bench_device::InMemoryLink;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, Cause, DeviceIdentity, DeviceState, DownReason, NetworkState, Operation, Outcome,
    ScanScope, StationAddress, Update, Updates, WriteBlocked,
};

use crate::support::{
    Bench, INSTANCE, POLL, READ, SECOND, device_id, downs, i_am, person, point, samples, source,
    sources, waiting,
};

/// Whether the node may write to the device.
fn may_write(bench: &Bench) -> Result<(), WriteBlocked> {
    bench.write.may_write(device_id())
}

/// A bench with another device in the place of the one configured, which was read before.
async fn replaced() -> (Bench, kelva_bench_device::SimulatedDevice, Updates) {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    assert_eq!(may_write(&bench), Ok(()));
    let other = bench.start_device(INSTANCE + 1).await;
    bench.pass(POLL).await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    assert!(lost.iter().all(|down| down.reason == DownReason::Replaced));
    assert_still_replaced(&bench);
    (bench, other, updates)
}

fn assert_still_replaced(bench: &Bench) {
    assert_eq!(bench.device().state, DeviceState::Replaced);
    assert_eq!(bench.device().replacements, 1);
    assert_eq!(bench.device().points_down, 3);
    assert_eq!(may_write(bench), Err(WriteBlocked::Replaced));
}

/// Lets `seconds` pass and fails if the device ever looks like the one configured on the way.
async fn pass_replaced(bench: &Bench, seconds: u32) {
    for _ in 0..seconds * 2 {
        bench.pass(SECOND / 2).await;
        assert_still_replaced(bench);
    }
}

/// The configured device comes back, and that alone ends it.
async fn comes_back(bench: &Bench, updates: &mut Updates) {
    let _again = bench.start_device(INSTANCE).await;
    bench.pass(61 * SECOND).await;
    assert_eq!(samples(updates).await.len(), 3);
    assert_eq!(bench.device().state, DeviceState::Online);
    assert_eq!(bench.device().replacements, 1);
    assert_eq!(may_write(bench), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn a_replaced_device_stays_so_over_lost_answers_and_over_a_new_link() {
    let (bench, other, mut updates) = replaced().await;
    let since = bench.device().since;
    // One answer is lost.
    other.lose_answers();
    let missed = bench.device().missed;
    while bench.device().missed == missed {
        pass_replaced(&bench, 1).await;
    }
    other.resume_answering();
    pass_replaced(&bench, 70).await;

    // The other device is switched off for long, and the link is opened again meanwhile.
    other.stop_answering();
    pass_replaced(&bench, 300).await;
    assert!(bench.read.health().reopened > 2);
    other.resume_answering();
    pass_replaced(&bench, 120).await;
    assert_eq!(bench.device().since, since);
    assert_eq!(waiting(&mut updates).await, []);
    comes_back(&bench, &mut updates).await;
}

#[tokio::test(start_paused = true)]
async fn a_replaced_device_stays_so_when_the_driver_fails_and_starts_again() {
    let (bench, other, mut updates) = replaced().await;
    bench.link.cut_off_node();
    pass_replaced(&bench, 65).await;
    let state = bench.read.health().state;
    assert!(matches!(state, NetworkState::Down { .. }), "{state:?}");
    // A point that joins now has the same cause.
    let late = vec![source(9, READ[0].object())];
    let mut late = bench.read.watch(late).unwrap();
    assert_eq!(downs(&mut late).await[0].reason, DownReason::Replaced);
    bench.read.unwatch(&[point(9)]);

    // It starts again with the other device silent at first.
    other.stop_answering();
    bench.link.reconnect_node();
    pass_replaced(&bench, 120).await;
    assert!(bench.read.health().restarts > 2);
    other.resume_answering();
    pass_replaced(&bench, 120).await;
    assert_eq!(waiting(&mut updates).await, []);
    comes_back(&bench, &mut updates).await;
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_replaced_while_the_driver_is_down_is_never_free_to_write_to() {
    let (bench, _device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.settle().await;
    bench.link.cut_off_node();
    bench.pass(POLL).await;
    assert_eq!(may_write(&bench), Err(WriteBlocked::NotRunning));
    let other = bench.start_device(INSTANCE + 1).await;
    other.stop_answering();
    bench.link.reconnect_node();
    for second in 0..120 {
        if second == 12 {
            other.resume_answering();
        }
        bench.pass(SECOND).await;
        assert!(may_write(&bench).is_err(), "{second}");
    }
    assert_still_replaced(&bench);
    // Nor after the end, when nothing is asked any more.
    bench.task.stop().await;
    let blocked = bench.write.may_write(device_id());
    assert_eq!(blocked, Err(WriteBlocked::Replaced));
    let last = bench.read.health().devices[0].state;
    assert_eq!(last, DeviceState::Replaced);
}

#[tokio::test(start_paused = true)]
async fn only_a_device_that_answered_for_itself_and_is_not_lost_may_be_written_to() {
    let bench = Bench::new(Limits::default());
    assert_eq!(may_write(&bench), Err(WriteBlocked::NotRunning));
    let elsewhere = DeviceId::mint(std::time::UNIX_EPOCH, [9; 10]).unwrap();
    let unknown = WriteBlocked::UnknownDevice(elsewhere);
    assert_eq!(bench.write.may_write(elsewhere), Err(unknown));

    // Nobody knows who is there before the first answer, also not after a first miss.
    let mut updates = bench.read.watch(sources(&READ)).unwrap();
    bench.pass(4 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Online);
    assert_eq!(may_write(&bench), Err(WriteBlocked::NotConfirmed));
    let device = bench.start_device(INSTANCE).await;
    bench.pass(2 * POLL).await;
    assert_eq!(may_write(&bench), Ok(()));

    // One lost answer takes nothing away, and a loss does.
    device.stop_answering();
    while bench.device().missed == 0 {
        bench.pass(SECOND / 2).await;
    }
    assert_eq!(may_write(&bench), Ok(()));
    bench.pass(30 * SECOND).await;
    let lost = may_write(&bench).unwrap_err();
    let reason = DownReason::NoAnswer { missed: 3 };
    assert!(matches!(lost, WriteBlocked::DeviceLost(_)), "{lost:?}");
    let text = WriteBlocked::DeviceLost(reason).to_string();
    assert_eq!(
        text,
        "the device is lost: the device did not answer 3 requests in a row"
    );
    device.resume_answering();
    bench.pass(61 * SECOND).await;
    assert_eq!(may_write(&bench), Ok(()));

    // After a failure of the driver the device has to say again who it is.
    device.stop_answering();
    bench.link.cut_off_node();
    bench.pass(POLL + SECOND).await;
    assert_eq!(may_write(&bench), Err(WriteBlocked::NotRunning));
    bench.link.reconnect_node();
    while bench.read.health().state != NetworkState::Up {
        bench.pass(SECOND / 10).await;
    }
    assert_eq!(may_write(&bench), Err(WriteBlocked::NotConfirmed));
    device.resume_answering();
    bench.pass(2 * POLL).await;
    assert_eq!(may_write(&bench), Ok(()));

    let last = waiting(&mut updates).await.pop();
    assert!(matches!(last, Some(Update::Sample(_))), "{last:?}");
    bench.task.stop().await;
    let stopped = bench.write.may_write(device_id());
    assert_eq!(stopped, Err(WriteBlocked::NotRunning));
}

/// How the collection of the points 1, 2 and 3 can end.
#[derive(Clone, Copy, Debug)]
enum End {
    Unwatched,
    OneByOne,
    StreamDropped,
    /// While a read of them is under way, so that its answer comes after.
    InTheMiddle,
}

#[tokio::test(start_paused = true)]
async fn nothing_may_be_written_to_a_device_while_none_of_its_points_is_collected() {
    let ends = [
        End::Unwatched,
        End::OneByOne,
        End::StreamDropped,
        End::InTheMiddle,
    ];
    for end in ends {
        let (bench, device) = Bench::with_device().await;
        let updates = bench.watch(&READ);
        bench.settle().await;
        assert_eq!(may_write(&bench), Ok(()));
        let all = [point(1), point(2), point(3)];
        // What is dropped with the stream is kept for the other ways.
        let mut kept = Some(updates);
        match end {
            End::Unwatched => bench.read.unwatch(&all),
            End::OneByOne => {
                bench.read.unwatch(&all[..1]);
                bench.read.unwatch(&all[1..2]);
                assert_eq!(may_write(&bench), Ok(()));
                bench.read.unwatch(&all[2..]);
            }
            End::StreamDropped => kept = None,
            End::InTheMiddle => {
                device.answer_after(SECOND);
                bench.pass(POLL).await;
                bench.read.unwatch(&all);
                device.answer_after(std::time::Duration::ZERO);
            }
        }
        assert_eq!(
            may_write(&bench),
            Err(WriteBlocked::NotConfirmed),
            "{end:?}"
        );
        bench.pass(2 * SECOND).await;
        assert_eq!(
            may_write(&bench),
            Err(WriteBlocked::NotConfirmed),
            "{end:?}"
        );

        // Nobody asks who is there now, and it is another one.
        let other = bench.start_device(INSTANCE + 1).await;
        bench.pass(60 * SECOND).await;
        assert_eq!(
            may_write(&bench),
            Err(WriteBlocked::NotConfirmed),
            "{end:?}"
        );

        // Only a new answer tells again.
        other.stop_answering();
        let mut again = bench.read.watch(vec![source(9, READ[0].object())]).unwrap();
        assert_eq!(
            may_write(&bench),
            Err(WriteBlocked::NotConfirmed),
            "{end:?}"
        );
        bench.pass(SECOND).await;
        assert_eq!(
            may_write(&bench),
            Err(WriteBlocked::NotConfirmed),
            "{end:?}"
        );
        let _again = bench.start_device(INSTANCE).await;
        bench.pass(2 * POLL).await;
        assert_eq!(samples(&mut again).await.len(), 1);
        assert_eq!(may_write(&bench), Ok(()), "{end:?}");
        drop(kept);
    }
}

#[tokio::test(start_paused = true)]
async fn a_point_that_follows_one_whose_stream_was_dropped_needs_an_answer_of_its_own() {
    let (bench, device) = Bench::with_device().await;
    let updates = bench.watch(&READ);
    bench.settle().await;
    device.stop_answering();
    drop(updates);
    let _next = bench.read.watch(vec![source(9, READ[0].object())]).unwrap();
    assert_eq!(may_write(&bench), Err(WriteBlocked::NotConfirmed));
    device.resume_answering();
    bench.pass(2 * POLL).await;
    assert_eq!(may_write(&bench), Ok(()));
}

/// A call that is not a regular read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Beside {
    ReadNow,
    Inventory,
    Scan,
}

impl Beside {
    const ALL: [Self; 3] = [Self::ReadNow, Self::Inventory, Self::Scan];

    /// Makes the call, and gives its error if it fails.
    async fn call(self, bench: &Bench, cause: Cause) -> Result<(), CallError> {
        let any = ScanScope::BacnetInstances(0..=4_194_302);
        match self {
            Self::ReadNow => bench.read.read_now(&[point(1)], cause).await.map(drop),
            Self::Inventory => bench.read.inventory(device_id(), cause).await.map(drop),
            Self::Scan => bench.read.scan(any, cause).await.map(drop),
        }
    }
}

/// Regular reads so far apart that none comes while a test looks at another call.
fn seldom() -> Limits {
    Limits {
        poll_interval: 600 * SECOND,
        longest_probe_wait: 600 * SECOND,
        ..Limits::default()
    }
}

#[tokio::test(start_paused = true)]
async fn any_call_that_meets_another_device_takes_every_point_down_at_once() {
    for beside in Beside::ALL {
        for cause in [person(), Cause::CommandAuthority] {
            let (bench, _device) = Bench::with_limits(seldom()).await;
            let mut updates = bench.watch(&READ);
            bench.settle().await;
            samples(&mut updates).await;
            let _other = bench.start_device(INSTANCE + 1).await;
            assert_eq!(may_write(&bench), Ok(()));

            let met = beside.call(&bench, cause).await;
            let expected = match beside {
                Beside::Scan => Ok(()),
                Beside::ReadNow | Beside::Inventory => Err(CallError::WrongDevice),
            };
            assert_eq!(met, expected, "{beside:?}");
            assert_still_replaced(&bench);
            let lost = downs(&mut updates).await;
            assert_eq!(lost.len(), 3, "{beside:?}");
            for down in &lost {
                assert_eq!((down.reason, down.is_alone), (DownReason::Replaced, false));
            }
            let health = bench.device();
            assert_eq!(health.identity, Some(DeviceIdentity::Bacnet(INSTANCE)));
            let last = health.last_replacement.unwrap();
            assert_eq!([health.since, lost[0].at], [last.at; 2]);
            assert_eq!(health.last_error.unwrap().at, last.at);
            assert_eq!(bench.read.health().state, NetworkState::Degraded);

            // It is the same news however often it comes, and the other one's name is added.
            let other = DeviceIdentity::Bacnet(INSTANCE + 1);
            for again in [Beside::Scan, beside] {
                // A lost device is not asked for a point now.
                let _ = again.call(&bench, cause).await;
            }
            assert_still_replaced(&bench);
            let named = bench.device().last_replacement.unwrap();
            assert_eq!((named.at, named.by), (last.at, Some(other)), "{beside:?}");
            assert_eq!(waiting(&mut updates).await, []);
            let polls = bench.exchanges().into_iter();
            let polls = polls.filter(|one| one.operation == Some(Operation::Poll));
            assert_eq!(polls.count(), 1);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn another_device_that_comes_in_the_middle_of_an_inventory_is_found_by_its_list() {
    let (bench, device) = Bench::with_limits(seldom()).await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    device.answer_after(SECOND);
    let inventory = Beside::Inventory.call(&bench, person());
    let (met, _other) = tokio::join!(inventory, async {
        bench.pass(SECOND / 2).await;
        let other = bench.start_device(INSTANCE + 1).await;
        bench.pass(SECOND).await;
        other
    });
    assert_eq!(met, Err(CallError::WrongDevice));
    assert_still_replaced(&bench);
    assert_eq!(downs(&mut updates).await.len(), 3);
    let outcomes: Vec<_> = bench.exchanges().iter().map(|one| one.outcome).collect();
    let expected = [Outcome::Answered, Outcome::Answered, Outcome::WrongDevice];
    assert_eq!(outcomes, expected);
}

/// The configured device refuses its whole list, and another one is asked how long it is.
#[tokio::test(start_paused = true)]
async fn another_device_that_is_asked_for_the_number_of_objects_is_found_by_that() {
    let (bench, device) = Bench::with_limits(Limits {
        requests_per_second: 1,
        ..seldom()
    })
    .await;
    device.withhold_whole_list();
    let inventory = Beside::Inventory.call(&bench, person());
    let (met, _other) = tokio::join!(inventory, async {
        // The facts, and a second later the list. The next question waits for the pace.
        bench.pass(3 * SECOND / 2).await;
        assert_eq!(bench.link.sent_by_node().len(), 2);
        let other = bench.start_device(INSTANCE + 1).await;
        bench.pass(SECOND).await;
        other
    });
    assert_eq!(met, Err(CallError::WrongDevice));
    let of_the_list = bench.exchanges().pop().unwrap();
    assert_eq!(of_the_list.outcome, Outcome::WrongDevice);
}

#[tokio::test(start_paused = true)]
async fn only_a_regular_read_ends_a_replacement_and_not_the_answer_to_another_call() {
    let (bench, device) = Bench::with_limits(seldom()).await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    let _other = bench.start_device(INSTANCE + 1).await;
    Beside::Inventory.call(&bench, person()).await.unwrap_err();
    waiting(&mut updates).await;
    drop(device);
    let _device = bench.start_device(INSTANCE).await;
    for beside in [Beside::Inventory, Beside::Scan] {
        assert_eq!(beside.call(&bench, person()).await, Ok(()));
        assert_still_replaced(&bench);
    }
    let refused = Beside::ReadNow.call(&bench, person()).await;
    assert_eq!(refused, Err(CallError::DeviceLost(DownReason::Replaced)));
    assert_eq!(waiting(&mut updates).await, []);

    bench.pass(601 * SECOND).await;
    assert_eq!(samples(&mut updates).await.len(), 3);
    assert_eq!(bench.device().state, DeviceState::Online);
    assert_eq!(may_write(&bench), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn an_announcement_counts_only_from_the_configured_address_and_under_another_instance() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    let behind = |network, mac: &[u8]| {
        let mac_address = mac.into();
        Some(NpduAddress {
            network,
            mac_address,
        })
    };
    let here = InMemoryLink::DEVICE_MAC;
    let scan = async |mac, announced| {
        let call = Beside::Scan.call(&bench, person());
        let (found, ()) = tokio::join!(call, async {
            bench.settle().await;
            bench.link.hand_to_node_from(mac, announced);
            bench.pass(4 * SECOND).await;
        });
        found.unwrap();
    };
    let mut neighbour = here;
    neighbour[5] ^= 1;
    for (mac, harmless) in [
        (here, i_am(INSTANCE, 1476, None)),
        (neighbour, i_am(INSTANCE + 1, 1476, None)),
        // Behind a router, also with the same octets: on another network they are another address.
        (here, i_am(INSTANCE + 1, 1476, behind(7, &[9]))),
        (neighbour, i_am(INSTANCE + 2, 1476, behind(7, &here))),
    ] {
        scan(mac, harmless).await;
        bench.pass(POLL).await;
        assert_eq!(bench.device().replacements, 0);
        assert_eq!(may_write(&bench), Ok(()));
        let found = waiting(&mut updates).await;
        assert!(found.iter().all(|one| matches!(one, Update::Sample(_))));
    }
    scan(here, i_am(INSTANCE + 3, 1476, None)).await;
    let last = bench.device().last_replacement.unwrap();
    assert_eq!(last.by, Some(DeviceIdentity::Bacnet(INSTANCE + 3)));
    // It was not true, and the next regular read says so.
    bench.pass(2 * POLL).await;
    assert_eq!(bench.device().state, DeviceState::Online);
    assert_eq!(may_write(&bench), Ok(()));
}

/// Whoever holds the write half decides by this address whether anything may be sent there.
#[tokio::test(start_paused = true)]
async fn the_address_of_a_device_is_the_configured_one_whoever_answers_and_no_other_device_has_one()
{
    let bench = Bench::new(Limits::default());
    // As it was configured. That the octets are those of an address on loopback makes it none.
    let configured = Some(StationAddress::Mac(InMemoryLink::DEVICE_MAC.to_vec()));
    let address = |bench: &Bench| bench.write.address_of(device_id());
    assert_eq!(address(&bench), configured);
    let another = DeviceId::mint(UNIX_EPOCH, [99; 10]).unwrap();
    assert_eq!(bench.write.address_of(another), None);
    assert_eq!(bench.link.sent_by_node().len(), 0);

    let _device = bench.start_device(INSTANCE).await;
    let _updates = bench.watch(&READ);
    bench.settle().await;
    assert_eq!(address(&bench), configured);
    let _other = bench.start_device(INSTANCE + 1).await;
    bench.pass(2 * POLL).await;
    assert_eq!(bench.device().state, DeviceState::Replaced);
    assert_eq!(address(&bench), configured);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_another_call_found_replaced_is_probed_as_often_as_after_a_regular_read() {
    let (bench, device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    // A long loss before it, after which the probes are far apart.
    device.stop_answering();
    bench.pass(300 * SECOND).await;
    device.resume_answering();
    bench.pass(62 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Online);

    let _other = bench.start_device(INSTANCE + 1).await;
    Beside::ReadNow.call(&bench, person()).await.unwrap_err();
    assert_still_replaced(&bench);
    let before = bench.exchanges().len();
    bench.pass(36 * SECOND).await;
    let probes = bench.exchanges().split_off(before);
    assert!(
        probes
            .iter()
            .all(|one| one.operation == Some(Operation::Probe))
    );
    // Within 5 seconds, 10 later and 20 later.
    assert_eq!(probes.len(), 3);
}
