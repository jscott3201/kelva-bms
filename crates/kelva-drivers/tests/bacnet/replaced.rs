//! Another device in the place of the one that was configured, and what may be written then.

use kelva_base::id::DeviceId;
use kelva_drivers::contract::{
    DeviceState, DownReason, NetworkState, Update, Updates, WriteBlocked,
};

use crate::support::{
    Bench, INSTANCE, POLL, READ, SECOND, device_id, downs, point, samples, source, sources, waiting,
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
    let bench = Bench::new(kelva_drivers::bacnet::Limits::default());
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
