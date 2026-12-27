//! One device without a socket, on a clock that the tests move.

use bacnet_client::client::{BACnetClient, ClientConfig};
use bacnet_encoding::primitives::decode_application_value;
use bacnet_objects::database::ObjectDatabase;
use bacnet_transport::loopback::LoopbackTransport;
use kelva_bench_load::plan::LONGEST_RUN;
use tokio::sync::RwLock;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::time::{advance, sleep};

use super::*;
use crate::tests::mix_that_changes_every;

const SEED: u32 = 7;

impl<T: TransportPort + 'static> Device<T> {
    /// Its link ends, and nothing says so.
    pub fn die_in_silence(&self) {
        self.server.transport().unwrap().abort();
    }

    /// It knows no class but the first any more, so the first change of another one panics.
    pub fn forget_its_points(&mut self) {
        let mut mix: serde_json::Value =
            serde_json::from_str(include_str!("../../../../mix.json")).unwrap();
        mix["classes"].as_array_mut().unwrap().truncate(1);
        self.mix = Mix::read(mix.to_string().as_bytes()).unwrap();
    }

    /// The points themselves. Who holds them keeps the device from writing one and from reading it back.
    pub fn points(&self) -> Arc<RwLock<ObjectDatabase>> {
        self.server.database().clone()
    }

    /// Whether somebody asked it for something, and it had room for the request.
    pub fn was_asked(&self) -> bool {
        let requests = self.server.request_admission_counters();
        requests.confirmed_admitted_total > 0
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
    let database = device.points();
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

/// The stack looks once a second whether a point is in alarm. A notification that no change explains would come to
/// somebody who subscribed before that.
#[tokio::test(start_paused = true)]
async fn no_point_is_in_alarm_and_a_subscriber_hears_of_each_change_and_of_nothing_else() {
    let mix = mix_that_changes_every(5);
    let (mut device, other_end) = device(&mix).await;
    let mac = device.mac().to_vec();
    let client = BACnetClient::start(ClientConfig::default(), other_end).await;
    let client = client.unwrap();
    let mut events = client.cov_notifications();
    let mut hears = || {
        let mut heard = 0;
        loop {
            match events.try_recv() {
                Ok(_) => heard += 1,
                Err(TryRecvError::Empty) => return heard,
                Err(other) => panic!("{other}"),
            }
        }
    };
    let object = |(class, point, _): (usize, u32, Value)| {
        object_id(mix.classes()[class].object, class, point).unwrap()
    };
    let objects: Vec<_> = Plan::new(&mix, SEED, 0).values().map(object).collect();
    for (id, object) in (1..).zip(&objects) {
        let subscribed = client.subscribe_cov(&mac[..], id, *object, false, Some(600));
        subscribed.await.unwrap();
    }
    let begin = Instant::now();
    sleep(Duration::from_secs(5)).await;
    assert_eq!(hears(), 50, "the first value of each point");

    let (_end, told) = watch::channel(Duration::from_secs(5));
    let made = device.change(Instant::now(), told).await.unwrap();
    sleep(Duration::from_secs(5)).await;
    assert_eq!(begin.elapsed(), Duration::from_secs(15));
    assert_eq!(hears(), made.changes.iter().sum::<u64>());
    for object in objects {
        for (property, quiet) in [
            (
                PropertyIdentifier::STATUS_FLAGS,
                PropertyValue::BitString {
                    unused_bits: 4,
                    data: vec![0],
                },
            ),
            (
                PropertyIdentifier::EVENT_STATE,
                PropertyValue::Enumerated(0),
            ),
        ] {
            let answer = client.read_property(&mac[..], object, property, None).await;
            let (read, _) = decode_application_value(&answer.unwrap().property_value, 0).unwrap();
            assert_eq!(read, quiet, "{property} of {object}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_client_can_have_64_subscriptions_at_a_device_and_16_of_them_without_a_lifetime() {
    let mix = Mix::shipped().unwrap();
    for (lifetime, most) in [(Some(600), 64), (None, 16)] {
        let (device, other_end) = device(&mix).await;
        let client = BACnetClient::start(ClientConfig::default(), other_end).await;
        let client = client.unwrap();
        let object = object_id(mix.classes()[0].object, 0, 0).unwrap();
        for id in 1..=most + 1 {
            let subscribed = client.subscribe_cov(device.mac(), id, object, false, lifetime);
            assert_eq!(subscribed.await.is_ok(), id <= most, "{id}, {lifetime:?}");
        }
    }
}

/// Whoever holds the points, such as a request that is being answered, keeps the device from writing.
#[tokio::test(start_paused = true)]
async fn a_change_is_counted_as_begun_before_its_point_can_have_it_and_as_made_after_it() {
    let mix = mix_that_changes_every(5);
    let (mut device, _other_end) = device(&mix).await;
    let (counts, database) = (device.counts(), device.points());
    let (_end, told) = watch::channel(Duration::from_secs(5));
    let held = database.write().await;
    let changes = tokio::spawn(async move { device.change(Instant::now(), told).await });
    sleep(Duration::from_secs(1)).await;
    assert_eq!((counts.begun(), counts.made()), (1, 0));
    drop(held);
    let made: u64 = changes.await.unwrap().unwrap().changes.iter().sum();
    assert_eq!((counts.begun(), counts.made()), (made, made));
}

/// An accumulator that is out of service drops its pulses, and the stack gives no error.
#[tokio::test(start_paused = true)]
async fn a_change_that_the_point_did_not_take_is_begun_and_never_made() {
    let mix = mix_that_changes_every(5);
    let (mut device, _other_end) = device(&mix).await;
    for point in 0..mix.classes()[4].points {
        let meter = object_id(mix.classes()[4].object, 4, point).unwrap();
        let mut database = device.server.database().write().await;
        let out = PropertyIdentifier::OUT_OF_SERVICE;
        let meter = database.get_mut(&meter).unwrap();
        meter
            .write_property(out, None, PropertyValue::Boolean(true), None)
            .unwrap();
    }
    let (_end, told) = watch::channel(LONGEST_RUN);
    device.change(Instant::now(), told).await.unwrap_err();
    let counts = device.counts();
    assert_eq!(counts.begun(), counts.made() + 1);
}
