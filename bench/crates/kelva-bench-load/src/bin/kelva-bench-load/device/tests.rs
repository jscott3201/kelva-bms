//! One device without a socket, on a clock that the tests move.

use bacnet_objects::database::ObjectDatabase;
use bacnet_transport::loopback::LoopbackTransport;
use bacnet_types::enums::PropertyIdentifier;
use kelva_bench_load::plan::LONGEST_RUN;
use tokio::sync::RwLock;
use tokio::time::advance;

use super::*;
use crate::tests::mix_that_changes_every;

const SEED: u32 = 7;

impl<T: TransportPort + 'static> Device<T> {
    /// Its link ends, and nothing says so.
    pub fn die_in_silence(&self) {
        self.server.transport().unwrap().abort();
    }
}

/// A device, and the other end of its link.
async fn device(mix: &Mix) -> (Device<LoopbackTransport>, LoopbackTransport) {
    let (link, other_end) = LoopbackTransport::pair(vec![1], vec![2]);
    let device = Device::start(mix, SEED, 0, Quiet(link)).await.unwrap();
    (device, other_end)
}

/// What every point is `at` this time of the run, by the plan alone.
fn planned(mix: &Mix, at: Duration) -> Vec<PropertyValue> {
    let plan = Plan::new(mix, SEED, 0);
    let mut points: Vec<_> = plan.values().collect();
    for change in plan.take_while(|change| change.at <= at) {
        let mut of_class = points.iter_mut().filter(|it| it.0 == change.class);
        of_class.nth(change.point as usize).unwrap().2 = change.value;
    }
    points.into_iter().map(|it| on_the_wire(it.2)).collect()
}

/// What every point is in the device now.
async fn served(database: &RwLock<ObjectDatabase>, mix: &Mix) -> Vec<PropertyValue> {
    let database = database.read().await;
    let value = |(class, point, _): (usize, u32, Value)| {
        let object = object_id(mix.classes()[class].object, class, point).unwrap();
        let object = database.get(&object).unwrap();
        object.read_property(PropertyIdentifier::PRESENT_VALUE, None)
    };
    let plan = Plan::new(mix, SEED, 0);
    plan.values().map(|point| value(point).unwrap()).collect()
}

/// Ten changes are due in each second. The machine stands still from the 20th second to the 30th.
#[tokio::test(start_paused = true)]
async fn a_machine_that_stands_still_makes_what_it_missed_once_and_goes_on_at_the_old_rate() {
    let mix = mix_that_changes_every(5);
    let (mut device, _other_end) = device(&mix).await;
    let database = device.server.database().clone();
    let (begin, length) = (Instant::now(), Duration::from_secs(60));
    let (_end, told) = watch::channel(length);
    let changes = tokio::spawn(async move { device.change(begin, told).await });
    for second in (0..=20).chain(31..60) {
        if second == 31 {
            advance(Duration::from_secs(10)).await;
        }
        let at = Duration::from_secs(second);
        sleep_until(begin + at).await;
        let served = served(&database, &mix).await;
        assert_eq!(served, planned(&mix, at), "after {second} s");
    }
    let made = changes.await.unwrap().unwrap();
    assert_eq!(begin.elapsed(), length);
    assert_eq!(made.changes, Plan::new(&mix, SEED, 0).due_by(length));
    let stood_still = Duration::from_secs(9)..=Duration::from_secs(10);
    assert!(stood_still.contains(&made.latest), "{:?}", made.latest);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_waits_for_its_next_change_ends_at_once_when_it_is_told() {
    let mix = Mix::shipped().unwrap();
    for is_told in [true, false] {
        let (mut device, _other_end) = device(&mix).await;
        let (begin, stop) = (Instant::now(), Duration::from_millis(10_500));
        let (end, told) = watch::channel(LONGEST_RUN);
        let changes = tokio::spawn(async move { device.change(begin, told).await });
        sleep_until(begin + stop).await;
        if is_told {
            end.send_replace(stop);
        } else {
            drop(end);
        }
        let made = changes.await.unwrap().unwrap();
        assert_eq!(begin.elapsed(), stop);
        assert_eq!(made.changes, Plan::new(&mix, SEED, 0).due_by(stop));
    }
}
