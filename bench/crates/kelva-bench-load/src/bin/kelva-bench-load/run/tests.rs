//! A handful of devices over UDP on this machine, in real time: what a client reads of them, and how a run ends.

use std::future::{pending, poll_fn};
use std::net::UdpSocket;
use std::task::Poll;

use bacnet_client::client::{BACnetClient, ClientConfig, CovEvent};
use bacnet_encoding::primitives::{decode_application_value, encode_property_value};
use bacnet_types::enums::{ObjectType, PropertyIdentifier};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_load::mix::ObjectKind;
use kelva_bench_load::plan::LONGEST_RUN;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

use super::*;
use crate::cost::FILES_OF_A_DEVICE;
use crate::device::{object_id, on_the_wire};
use crate::link::Quiet;
use crate::tests::{mix_of, mix_that_changes_every};

const SEED: u32 = 7;
const LOCALHOST: Ipv4Addr = Ipv4Addr::LOCALHOST;
/// Longer than anything here takes on a machine that is busy.
const LONG: Duration = Duration::from_secs(20);

fn settings(mix: Mix, length: Duration) -> Settings {
    Settings {
        load: "handful",
        devices: 3,
        mix,
        seed: SEED,
        length,
        address: LOCALHOST,
        answer_within: Duration::from_secs(3),
        ask_all_within: Duration::from_secs(1),
    }
}

/// A run that has to end by itself, long before the time that a test may take.
async fn ran(
    settings: &Settings,
    stop: impl Future<Output = ()>,
    ready: impl FnOnce(&[Place]) -> Result<(), String>,
) -> Result<Report, String> {
    let ended = timeout(
        LONG,
        run(settings, stop, |places| ready(places).map(|()| None)),
    )
    .await;
    let (report, mistakes) = ended.expect("the run does not end")?;
    assert_eq!(mistakes, [""; 0], "nobody asked for a check");
    Ok(report)
}

/// A client that has nothing to do with the run.
struct Reader(BACnetClient<Quiet<BipTransport>>);

impl Reader {
    async fn new() -> Self {
        let mut config = ClientConfig::default();
        config.requests = config.requests.with_apdu_timeout(LONG);
        config.requests = config.requests.with_apdu_retries(0);
        let start = async |link| BACnetClient::start(config.clone(), link).await;
        Self(on_a_free_port(LOCALHOST, start).await.unwrap())
    }

    async fn read(
        &self,
        place: Place,
        object: ObjectIdentifier,
        property: PropertyIdentifier,
    ) -> Result<PropertyValue, Error> {
        let mac = place.mac();
        let answer = self.0.read_property(&mac[..], object, property, None).await;
        Ok(decode_application_value(&answer?.property_value, 0)?.0)
    }
}

fn device_object(place: Place) -> ObjectIdentifier {
    ObjectIdentifier::new(ObjectType::DEVICE, place.instance).unwrap()
}

#[tokio::test]
async fn a_client_reads_each_device_its_points_and_their_units_as_the_plan_has_them() {
    let mix = Mix::shipped().unwrap();
    let settings = settings(mix.clone(), LONGEST_RUN);
    let before = open_files();
    let (devices, _asker) = start(&settings).await.unwrap();
    // A socket at the address itself and one for broadcasts, for each device and for the asker.
    assert_eq!(open_files() - before, 4 * FILES_OF_A_DEVICE as usize);
    assert!(devices.iter().all(|(_, device)| device.was_asked()));
    let reader = Reader::new().await;
    use PropertyIdentifier as Property;
    for (number, place) in (0_u32..).zip(places_of(&devices)) {
        assert_eq!(
            (place.address, place.instance),
            (LOCALHOST, 10_001 + number)
        );
        let device = device_object(place);
        let name = reader.read(place, device, Property::OBJECT_NAME).await;
        let expected = format!("Simulated device {}", place.instance);
        assert_eq!(name.unwrap(), PropertyValue::CharacterString(expected));
        let plan = Plan::new(&mix, SEED, number);
        assert_eq!(plan.values().count(), 50);
        for (class, point, value) in plan.values() {
            let class_number = class;
            let class = &mix.classes()[class];
            let object = object_id(class.object, class_number, point).unwrap();
            let read = async |property| reader.read(place, object, property).await;
            let name = PropertyValue::CharacterString(format!("{} {}", class.name, point + 1));
            assert_eq!(read(Property::OBJECT_NAME).await.unwrap(), name);
            let value = on_the_wire(value);
            assert_eq!(read(Property::PRESENT_VALUE).await.unwrap(), value);
            let units = match class.name.as_str() {
                "temperatures" => Some(62),
                "positions" => Some(98),
                "meters" => Some(19),
                _ => None,
            };
            let units = units.map(PropertyValue::Enumerated);
            assert_eq!(read(Property::UNITS).await.ok(), units, "{}", class.name);
            let is_analog = class.object == ObjectKind::AnalogInput;
            let least = is_analog.then(|| PropertyValue::Real(class.cov_increment()));
            assert_eq!(
                read(Property::COV_INCREMENT).await.ok(),
                least,
                "{}",
                class.name
            );
        }
    }
}

#[tokio::test]
async fn a_subscriber_hears_of_the_first_change_of_a_point() {
    let mix = mix_that_changes_every(1);
    let is_position = |change: &kelva_bench_load::plan::Change| change.class == 1;
    let first = Plan::new(&mix, SEED, 2).find(is_position).unwrap();
    let settings = settings(mix, first.at);
    let object = object_id(settings.mix.classes()[1].object, 1, first.point).unwrap();
    let (devices, asker) = start(&settings).await.unwrap();
    let place = devices[2].0;

    let reader = Reader::new().await;
    let mut events = reader.0.cov_notifications();
    let mac = place.mac();
    let subscribed = reader.0.subscribe_cov(&mac[..], 1, object, false, None);
    subscribed.await.unwrap();
    // The first notification says what the value is. The second one comes with the change.
    let mut hears = async || {
        let CovEvent::Object(event) = timeout(LONG, events.recv()).await.unwrap().unwrap() else {
            panic!("nobody asked for this kind");
        };
        let heard = event.notification;
        assert_eq!(heard.monitored_object_identifier, object);
        let mut values = heard.list_of_values.iter();
        let is_value = PropertyIdentifier::PRESENT_VALUE;
        let value = values
            .find(|it| it.property_identifier == is_value)
            .unwrap();
        decode_application_value(&value.value, 0).unwrap().0
    };
    let changed = on_the_wire(first.value);
    assert_ne!(hears().await, changed);
    let ended = change(&settings, devices, &asker, pending()).await;
    assert_eq!(hears().await, changed);
    assert_eq!(ended.unwrap().0, first.at);
}

/// 450 changes a second are due on the three devices, so a fraction of a second has many.
#[tokio::test]
async fn the_same_seed_and_length_give_the_same_changes_and_none_is_missing() {
    let settings = settings(mix_that_changes_every(1), Duration::from_millis(400));
    let mut reports = Vec::new();
    for _ in 0..2 {
        reports.push(ran(&settings, pending(), |_| Ok(())).await.unwrap());
    }
    assert_eq!(reports[0].classes, reports[1].classes);
    let report = &reports[0];
    let said = (report.load, report.devices, report.seed, report.seconds);
    assert_eq!(said, ("handful", 3, SEED, 0.4));
    let rows = report.classes.iter().zip(settings.mix.classes());
    for (number, (row, class)) in rows.enumerate() {
        let of_device = |device| Plan::new(&settings.mix, SEED, device).due_by(settings.length);
        let due = (0..3).map(|device| of_device(device)[number]).sum::<u64>();
        assert!(due > 0);
        assert_eq!((&row.name, row.due, row.made), (&class.name, due, due));
        assert_eq!(row.points, 3 * u64::from(class.points));
        assert!((row.configured - row.points as f64 * 0.4).abs() < 1e-9);
    }
    let cost = &report.generator;
    assert!(cost.start_cpu_seconds > 0.0 && cost.run_cpu_seconds > 0.0);
    assert!(cost.peak_memory_bytes > 1024 * 1024);
    assert!(report.latest_change_seconds < LONG.as_secs_f64());
}

/// Asked in turn, a device that died is found while the run goes on. The second of fifty has its turn after half a
/// second. In a run that is shorter than a round, it is found at the end.
#[tokio::test]
async fn a_device_that_dies_in_silence_ends_the_run_without_a_report_and_with_its_name() {
    for (devices, ask_all_within, length) in [
        (50, LONG + Duration::from_secs(5), LONGEST_RUN),
        (3, Duration::from_secs(3600), Duration::from_millis(100)),
    ] {
        let mut settings = settings(mix_that_changes_every(1), length);
        settings.devices = devices;
        settings.ask_all_within = ask_all_within;
        settings.answer_within = Duration::from_millis(300);
        let (devices, asker) = start(&settings).await.unwrap();
        let port = devices[1].0.port;
        devices[1].1.die_in_silence();
        let ended = change(&settings, devices, &asker, pending());
        let why = timeout(LONG, ended).await.unwrap().err().unwrap();
        let expected = format!("device 10002 at 127.0.0.1:{port} does not answer: ");
        assert!(why.starts_with(&expected), "{why}");
    }
}

/// Out of service, an input keeps its change for later and an accumulator drops the pulses. Neither refuses, so that
/// nobody would know.
#[tokio::test]
async fn a_change_that_its_point_does_not_take_ends_the_run_with_the_device_and_the_object() {
    let settings = settings(mix_that_changes_every(1), LONGEST_RUN);
    for class in [0, 4] {
        let (devices, asker) = start(&settings).await.unwrap();
        let place = devices[2].0;
        let mut plan = Plan::new(&settings.mix, SEED, 2);
        let first = plan.find(|change| change.class == class).unwrap();
        let object = object_id(settings.mix.classes()[class].object, class, first.point).unwrap();
        let reader = Reader::new().await;
        let mut yes = Default::default();
        encode_property_value(&mut yes, &PropertyValue::Boolean(true)).unwrap();
        let (mac, out, yes) = (
            place.mac(),
            PropertyIdentifier::OUT_OF_SERVICE,
            yes.to_vec(),
        );
        let written = reader
            .0
            .write_property(&mac[..], object, out, None, yes, None);
        written.await.unwrap();
        let ended = change(&settings, devices, &asker, pending());
        let said = timeout(LONG, ended).await.unwrap().err().unwrap();
        let expected = place.failed(format!("changed {object}"));
        assert!(said.starts_with(&expected), "{said}");
    }
}

#[tokio::test]
async fn a_device_whose_task_panics_ends_the_run_with_its_name() {
    let settings = settings(mix_that_changes_every(1), LONGEST_RUN);
    let (mut devices, asker) = start(&settings).await.unwrap();
    let place = devices[1].0;
    devices[1].1.forget_its_points();
    let ended = timeout(LONG, change(&settings, devices, &asker, pending())).await;
    let said = ended.unwrap().err();
    assert_eq!(said, Some(place.failed("panicked")));
}

/// The time begins to count when somebody first waits for the stop, which is after the points began to change.
#[tokio::test]
async fn a_stopped_run_ends_when_it_is_stopped_and_makes_no_change_after_it() {
    let settings = settings(mix_that_changes_every(1), LONGEST_RUN);
    let (devices, asker) = start(&settings).await.unwrap();
    let (begin, until_stop) = (Instant::now(), Duration::from_millis(300));
    let stop = async { sleep(until_stop).await };
    let ended = timeout(LONG, change(&settings, devices, &asker, stop)).await;
    let (until, all) = ended.unwrap().ok().unwrap();
    assert!((until_stop..=begin.elapsed()).contains(&until), "{until:?}");
    let last = all.iter().map(|(_, _, made)| made.last).max().unwrap();
    assert!(last > Duration::ZERO && last <= until, "{last:?}");
}

/// What the device `number` made when it was `latest` with one of its changes.
fn made(number: u32, changes: Vec<u64>, latest: Duration) -> (Place, Made) {
    let place = Place {
        address: LOCALHOST,
        port: 47_809,
        instance: FIRST_INSTANCE + number,
    };
    let made = Made {
        changes,
        last: Duration::ZERO,
        latest,
    };
    (place, made)
}

const NO_COST: Cost = Cost {
    start_cpu_seconds: 0.0,
    run_cpu_seconds: 0.0,
    peak_memory_bytes: 0,
};

/// The numbers of a run in which a device made one change more or one less than its plan has are no report.
#[tokio::test]
async fn a_count_that_is_not_that_of_the_plan_names_the_device_and_gives_no_report() {
    let settings = settings(Mix::shipped().unwrap(), Duration::from_secs(600));
    let due = Plan::new(&settings.mix, SEED, 1).due_by(settings.length);
    for (off, is_report) in [(0, true), (1, false), (-1, false)] {
        let mut changes = due.clone();
        changes[4] = changes[4].checked_add_signed(off).unwrap();
        let made = made(1, changes, Duration::ZERO);
        let named = made.0.failed("made ");
        let report = report(&settings, settings.length, vec![made], NO_COST).await;
        let is_named = |why: String| why.starts_with(&named);
        assert_eq!(report.is_ok(), is_report, "{off}");
        assert!(report.err().is_none_or(is_named), "{off}");
    }
}

#[tokio::test]
async fn the_latest_change_in_the_report_is_the_latest_of_all_devices() {
    let settings = settings(Mix::shipped().unwrap(), Duration::from_secs(600));
    let due = |number| Plan::new(&settings.mix, SEED, number).due_by(settings.length);
    let all = [(0, 2), (1, 5), (2, 3)];
    let all = all.map(|(number, ms)| made(number, due(number), Duration::from_millis(ms)));
    let report = report(&settings, settings.length, all.into(), NO_COST).await;
    assert_eq!(report.unwrap().latest_change_seconds, 0.005);
}

/// The processor works for a while before the points begin to change, and next to nothing afterwards.
#[tokio::test]
async fn what_the_start_costs_is_not_in_the_cost_of_the_run() {
    let settings = settings(Mix::shipped().unwrap(), Duration::from_millis(10));
    let work = Duration::from_millis(300);
    let ready = |_: &[Place]| {
        let begin = processor_time()?;
        while processor_time()? < begin + work {}
        Ok(())
    };
    let cost = ran(&settings, pending(), ready).await.unwrap().generator;
    let work = work.as_secs_f64();
    assert!(cost.start_cpu_seconds > work && cost.run_cpu_seconds < work);
}

fn open_files() -> usize {
    std::fs::read_dir("/dev/fd").unwrap().count()
}

/// Waits until no more files are open than `before`. A link that is dropped ends a moment later.
async fn all_closed(before: usize) {
    let closed = async {
        while open_files() > before {
            sleep(Duration::from_millis(1)).await;
        }
    };
    timeout(LONG, closed).await.expect("a device is left");
}

/// Stops at each point at which the start can be interrupted, one after the other, until a stop comes only after it.
#[tokio::test]
async fn a_stop_at_any_moment_of_the_start_leaves_no_device_and_nothing_is_ready() {
    let settings = settings(mix_that_changes_every(1), LONGEST_RUN);
    let before = open_files();
    let mut stops_at = 0;
    loop {
        let (mut polls, mut is_ready) = (0, false);
        let stop = poll_fn(|_| {
            polls += 1;
            if polls > stops_at {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        });
        let ready = |_: &[Place]| {
            is_ready = true;
            Ok(())
        };
        let ended = ran(&settings, stop, ready).await;
        all_closed(before).await;
        match ended {
            Ok(_) => break assert!(is_ready),
            Err(why) => assert_eq!(why, "told to stop before every device had answered"),
        }
        assert!(!is_ready, "stopped at {stops_at}");
        stops_at += 1;
    }
    assert!(stops_at > 3, "the start was interrupted {stops_at} times");
}

#[tokio::test]
async fn a_stop_in_the_middle_gives_a_report_of_what_was_due_by_then_and_frees_every_port() {
    let settings = settings(mix_that_changes_every(1), LONGEST_RUN);
    let before = open_files();
    let mut places: Vec<Place> = Vec::new();
    let (is_ready, begun) = oneshot::channel();
    let ready = |all: &[Place]| {
        places.extend(all);
        is_ready.send(()).map_err(|()| "nobody waits".to_owned())
    };
    let stop = async {
        begun.await.unwrap();
        sleep(Duration::from_millis(300)).await;
    };
    let report = ran(&settings, stop, ready).await;
    let report = report.unwrap();
    assert!(report.seconds > 0.0 && report.seconds < LONG.as_secs_f64());
    assert!(report.classes.iter().all(|it| it.due == it.made));
    assert!(report.classes.iter().map(|it| it.made).sum::<u64>() > 0);
    assert_eq!(places.len(), 3);
    for place in places {
        UdpSocket::bind((LOCALHOST, place.port)).unwrap();
    }
    all_closed(before).await;
}

#[tokio::test]
async fn a_run_whose_devices_cannot_start_or_whose_list_cannot_be_written_ends_with_the_reason() {
    let mut settings = settings(Mix::shipped().unwrap(), LONGEST_RUN);
    let before = open_files();
    let ended = ran(&settings, pending(), |_| Err("no list".to_owned())).await;
    assert_eq!(ended, Err("no list".to_owned()));
    all_closed(before).await;
    // Kept for documentation (RFC 5737), so no machine has it.
    settings.address = Ipv4Addr::new(192, 0, 2, 1);
    let why = ran(&settings, pending(), |_| Ok(())).await.unwrap_err();
    assert!(why.starts_with("device 10001 does not start: "), "{why}");
}

/// The address from which this machine would send to another one, when it has one beside loopback. Nothing is sent:
/// to connect a UDP socket only chooses the way.
fn an_address_beside_loopback() -> Option<Ipv4Addr> {
    // On the wildcard address: bound to 127.0.0.1, a socket finds no way to an address elsewhere.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(own) if !own.is_loopback() => Some(own),
        _ => None,
    }
}

/// The requests go to this machine itself and never leave it. This says what an asker sees and not which sockets there
/// are: the stack drops such a request too when a socket takes it in.
#[tokio::test]
async fn a_request_to_another_address_of_this_machine_gets_no_answer() {
    let Some(other) = an_address_beside_loopback() else {
        eprintln!("skipped: this machine has no IPv4 address beside loopback");
        return;
    };
    let settings = settings(Mix::shipped().unwrap(), LONGEST_RUN);
    let (devices, _asker) = start(&settings).await.unwrap();
    let place = devices[0].0;
    // A unicast of 17 octets that wants a reply: ReadProperty of the device object (type 8) for Object_Name (77).
    let mut request = vec![0x81, 0x0A, 0, 17, 1, 4, 0, 5, 1, 12, 0x0C];
    request.extend(((8 << 22) | place.instance).to_be_bytes());
    request.extend([0x19, 77]);
    // On the wildcard address, so that the request to `other` comes from an address that is not a loopback one.
    let socket = tokio::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await;
    let socket = socket.unwrap();
    for (address, within, answers) in [
        (LOCALHOST, LONG, true),
        (other, Duration::from_millis(300), false),
    ] {
        socket
            .send_to(&request, (address, place.port))
            .await
            .unwrap();
        let mut answer = [0; 1500];
        let heard = timeout(within, socket.recv(&mut answer)).await;
        assert_eq!(heard.is_ok(), answers, "asked at {address}: {heard:?}");
    }
}

/// A run that a reader checks. It gets `listed` of the devices in the list.
async fn checked(
    settings: &Settings,
    listed: impl FnOnce(&[Place]) -> Vec<Place>,
) -> Result<(Report, Vec<String>), String> {
    let ready = |places: &[Place]| Ok(Some(listed(places)));
    let ended = timeout(LONG, run(settings, pending(), ready)).await;
    ended.expect("the run does not end")
}

#[tokio::test]
async fn a_checked_run_without_a_mistake_says_what_the_reader_saw_and_what_it_took() {
    let settings = settings(mix_that_changes_every(1), Duration::from_millis(400));
    let (report, mistakes) = checked(&settings, <[_]>::to_vec).await.unwrap();
    assert_eq!(mistakes, [""; 0]);
    assert!(report.reader.unwrap().cpu_seconds > 0.0);
    for class in report.classes {
        assert!(
            class
                .seen
                .is_some_and(|seen| (1..=class.made).contains(&seen)),
            "{class:?}"
        );
    }
}

#[tokio::test]
async fn a_device_that_the_list_leaves_out_is_a_mistake_and_one_that_it_adds_ends_the_run() {
    let settings = settings(Mix::shipped().unwrap(), Duration::from_millis(10));
    let ended = checked(&settings, |places| places[1..].to_vec()).await;
    let mistakes = ended.unwrap().1;
    assert_eq!(mistakes.len(), 1, "{mistakes:?}");
    let is_named = |why: &str| why.starts_with("device 10001 at 127.0.0.1:");
    assert!(is_named(&mistakes[0]) && mistakes[0].ends_with(" is not in the list for readers"));

    let another = Place {
        port: 9,
        ..made(0, vec![], Duration::ZERO).0
    };
    let why = checked(&settings, |_| vec![another]).await.unwrap_err();
    assert!(is_named(&why) && why.ends_with(" is in the list for readers and not in the run"));
}

/// With 500 polled points in a device, and each device four times in the list, the reader has far more to do than the
/// end of the run, which is all that the test counts beside the two costs.
#[tokio::test]
async fn the_time_of_the_reader_is_not_in_that_of_the_generator() {
    let mix = mix_of(500, "polling");
    let settings = settings(mix, Duration::from_millis(10));
    let mut before = Duration::ZERO;
    let listed = |places: &[Place]| {
        before = processor_time().unwrap();
        places.repeat(4)
    };
    let (report, _) = checked(&settings, listed).await.unwrap();
    let all = (processor_time().unwrap() - before).as_secs_f64();
    let reader = report.reader.as_ref().unwrap().cpu_seconds;
    let both = report.generator.run_cpu_seconds + reader;
    assert!(
        both <= all && all - both < reader / 2.0,
        "{report:?} of {all}"
    );
}

#[tokio::test]
async fn a_reader_that_cannot_start_says_why_and_one_that_nobody_wants_any_more_is_gone() {
    let mix = Mix::shipped().unwrap();
    let before = open_files();
    let start = |address| crate::reader::Reader::start(&mix, SEED, address, LONG, Vec::new());
    drop(start(LOCALHOST).await.unwrap());
    all_closed(before).await;
    // Kept for documentation (RFC 5737), so no machine has it.
    let why = start(Ipv4Addr::new(192, 0, 2, 1)).await.unwrap_err();
    assert!(why.starts_with("the reader failed: its client: "), "{why}");
}

/// Of the seeds, the first that gives some class far more changes than the mix has. The same run without a check says so
/// in its report and nowhere else.
#[tokio::test]
async fn a_class_off_its_rate_is_a_mistake_only_when_the_run_is_checked() {
    let mut settings = settings(mix_that_changes_every(60), Duration::from_millis(400));
    let is_off = |seed: &u32| {
        let due = |device| Plan::new(&settings.mix, *seed, device).due_by(settings.length)[0];
        !rate::holds(48.0 * 0.4 / 60.0, (0..3).map(due).sum())
    };
    settings.seed = (0..).find(is_off).unwrap();
    let report = ran(&settings, pending(), |_| Ok(())).await.unwrap();
    assert!(!report.classes[0].holds);
    assert!(report.classes.iter().any(|class| class.holds));
    let (_, mistakes) = checked(&settings, <[_]>::to_vec).await.unwrap();
    assert!(
        mistakes[0].starts_with("the class temperatures made "),
        "{mistakes:?}"
    );
}

#[tokio::test]
async fn a_generator_that_does_not_keep_up_is_a_mistake_and_so_is_a_reader_that_failed() {
    let settings = settings(Mix::shipped().unwrap(), Duration::from_secs(600));
    let due = Plan::new(&settings.mix, SEED, 0).due_by(settings.length);
    for (latest, is_late) in [(1000, false), (1001, true)] {
        let made = vec![made(0, due.clone(), Duration::from_millis(latest))];
        let report = report(&settings, settings.length, made, NO_COST).await;
        let mut report = report.unwrap();
        let mistakes = judge(&mut report, Err("the reader failed".to_owned()));
        assert_eq!(mistakes.last().unwrap(), "the reader failed");
        assert_eq!(report.reader, None);
        assert_eq!(
            mistakes[0].starts_with("the generator did not keep up: "),
            is_late
        );
        // Three devices were to change, and one did.
        assert!(mistakes[1].starts_with("the class "), "{mistakes:?}");
    }
}
