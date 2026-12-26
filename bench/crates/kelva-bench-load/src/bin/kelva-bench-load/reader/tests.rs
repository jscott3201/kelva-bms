//! A device and the reader without a socket, on a clock that the tests move. Each frame between the two goes through the
//! hands of the test. What the thread does, and how a run is checked over UDP, is tested with the run.

use std::future::pending;

use bacnet_client::client::ClientConfig;
use bacnet_transport::loopback::LoopbackTransport;
use bacnet_transport::port::ReceivedNpdu;
use kelva_bench_load::plan::{LONGEST_RUN, Plan};
use tokio::sync::mpsc;

use super::*;
use crate::device::Device as Simulated;
use crate::link::Quiet;
use crate::tests::{mix_of, mix_that_changes_every};

const SEED: u32 = 7;
const PLACE: Place = Place {
    address: Ipv4Addr::LOCALHOST,
    port: 47_809,
    instance: FIRST_INSTANCE,
};

/// What a frame is, as far as a test wants to know it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// The reader asks for so many points.
    Read(usize),
    /// The reader subscribes to a point or renews that.
    Subscribes,
    /// The device tells a value to its subscriber.
    Tells,
    /// The device answers.
    Answers,
}

fn kind(frame: &[u8]) -> Kind {
    // Behind the two octets of the network layer: the type of the message, and in a request the service.
    match (frame[2] >> 4, frame.get(5)) {
        // Each point takes nine octets of the request.
        (0, Some(14)) => Kind::Read((frame.len() - 6) / 9),
        (0, Some(5)) => Kind::Subscribes,
        (1, _) => Kind::Tells,
        _ => Kind::Answers,
    }
}

/// The link between a device and its reader.
struct Wire {
    to_device: LoopbackTransport,
    of_device: mpsc::Receiver<ReceivedNpdu>,
    to_reader: LoopbackTransport,
    of_reader: mpsc::Receiver<ReceivedNpdu>,
}

impl Wire {
    /// Passes on each frame that `lets` lets through, which may change it, until the test has what it wants.
    async fn pass(&mut self, mut lets: impl FnMut(&mut Vec<u8>) -> bool) {
        loop {
            let (frame, to) = tokio::select! {
                Some(frame) = self.of_reader.recv() => (frame, &self.to_device),
                Some(frame) = self.of_device.recv() => (frame, &self.to_reader),
            };
            let mut frame = frame.npdu.to_vec();
            if lets(&mut frame) {
                to.send_unicast(&frame, &[]).await.unwrap();
            }
        }
    }
}

type Parts = (
    Simulated<LoopbackTransport>,
    Wire,
    Arc<Reading<LoopbackTransport>>,
);

/// A device that stands still, and its reader, which has room for `waiting` notifications.
async fn parts(mix: &Mix, waiting: usize) -> Parts {
    let (mac, other) = (PLACE.mac(), [127, 0, 0, 1, 1, 1]);
    let (link, mut to_device) = LoopbackTransport::pair(mac, other);
    let (mut to_reader, own) = LoopbackTransport::pair(mac, other);
    let device = Simulated::start(mix, SEED, 0, Quiet(link)).await.unwrap();
    let options = ClientOptions::default().with_cov_channel_capacity(waiting);
    let client = BACnetClient::start_with_options(ClientConfig::default(), own, options).await;
    let wire = Wire {
        of_device: to_device.start().await.unwrap(),
        to_device,
        of_reader: to_reader.start().await.unwrap(),
        to_reader,
    };
    let watched = vec![(PLACE, device.counts())];
    let reading = Reading::new(client.unwrap(), mix.clone(), SEED, watched).unwrap();
    (device, wire, reading)
}

/// What the reader found of a device whose points changed for `length`. `lets` gets each frame, and the time.
async fn found(
    mix: &Mix,
    length: Duration,
    waiting: usize,
    mut lets: impl FnMut(Duration, &mut Vec<u8>) -> bool,
) -> Found {
    let (mut device, mut wire, reading) = parts(mix, waiting).await;
    let (phase, told) = watch::channel(Phase::Runs);
    let begin = Instant::now();
    let changes = async {
        let (_end, until) = watch::channel(length);
        device.change(begin, until).await.unwrap();
        phase.send_replace(Phase::Ended);
        pending::<Found>().await
    };
    tokio::select! {
        found = reading.read_until_the_end(told) => found,
        never = changes => never,
        () = wire.pass(|frame| lets(begin.elapsed(), frame)) => panic!("the wire ended"),
    }
}

const PLENTY: usize = 1000;

#[tokio::test(start_paused = true)]
async fn a_device_is_read_subscribed_to_and_renewed_at_the_times_of_the_mix_and_nothing_is_wrong() {
    let mix = Mix::shipped().unwrap();
    let mut asked = Vec::new();
    let found = found(&mix, Duration::from_secs(601), PLENTY, |at, frame| {
        if let kind @ (Kind::Read(_) | Kind::Subscribes) = kind(frame) {
            asked.push((at.as_secs(), kind));
            // Unconfirmed, and for 300 seconds.
            let ending = [0x29, 0, 0x3A, 1, 0x2C];
            assert!(kind != Kind::Subscribes || frame.ends_with(&ending));
        }
        true
    });
    let found = found.await;
    assert_eq!(found.findings, [""; 0]);
    assert!(found.changes.iter().all(|seen| *seen > 0), "{found:?}");

    let mut expected = vec![(0, Kind::Read(50)), (601, Kind::Read(50))];
    // The temperatures and the modes are polled together.
    expected.extend((1..=20).map(|turn| (30 * turn, Kind::Read(30))));
    // The points with a subscription are read with the meters.
    expected.extend([300, 600].map(|at| (at, Kind::Read(20))));
    expected.extend(
        [0, 240, 480]
            .iter()
            .flat_map(|at| [(*at, Kind::Subscribes); 16]),
    );
    let in_order = |mut all: Vec<(u64, Kind)>| {
        all.sort_by_key(|(at, kind)| (*at, format!("{kind:?}")));
        all
    };
    assert_eq!(in_order(asked), in_order(expected));
}

/// Twenty changes are made while the request is on its way, and then while the answer is.
#[tokio::test(start_paused = true)]
async fn a_change_between_the_request_and_the_answer_makes_neither_the_old_nor_the_new_value_wrong()
{
    let mix = mix_that_changes_every(5);
    for is_answer_late in [false, true] {
        let (mut device, mut wire, reading) = parts(&mix, PLENTY).await;
        // As at the end of a run, so each point is read twice and that is all.
        let (_phase, told) = watch::channel(Phase::Ended);
        let read = tokio::spawn(reading.read_until_the_end(told));
        let mut frame = wire.of_reader.recv().await.unwrap();
        assert_eq!(kind(&frame.npdu), Kind::Read(50));
        if is_answer_late {
            wire.to_device.send_unicast(&frame.npdu, &[]).await.unwrap();
            frame = wire.of_device.recv().await.unwrap();
        }
        let until = Plan::new(&mix, SEED, 0).nth(19).unwrap().at;
        let (_end, until) = watch::channel(until);
        device.change(Instant::now(), until).await.unwrap();
        assert_eq!(device.counts().made(), 20);
        let to = if is_answer_late {
            &wire.to_reader
        } else {
            &wire.to_device
        };
        to.send_unicast(&frame.npdu, &[]).await.unwrap();
        let found = tokio::select! {
            found = read => found.unwrap(),
            () = wire.pass(|_| true) => panic!("the wire ended"),
        };
        assert_eq!(
            found.findings, [""; 0],
            "the answer is late: {is_answer_late}"
        );
    }
}

/// The device reads each change back before it counts it as made. Here it waits for that, while the notification and an
/// answer with the new value are on their way. The notification comes a second after everything is read.
#[tokio::test(start_paused = true)]
async fn a_value_that_is_not_counted_as_made_yet_is_not_wrong_nor_is_one_that_is_told_late() {
    let mix = mix_of(50, "cov");
    let (mut device, mut wire, reading) = parts(&mix, PLENTY).await;
    let (phase, told) = watch::channel(Phase::Runs);
    let read = tokio::spawn(reading.read_until_the_end(told));
    let soon = Duration::from_secs(1);
    let _ = timeout(soon, wire.pass(|_| true)).await;

    let (counts, points) = (device.counts(), device.points());
    let mut held = points.clone().write_owned().await;
    let first = Plan::new(&mix, SEED, 0).next().unwrap().at;
    let (_end, until) = watch::channel(LONGEST_RUN);
    let _changes = tokio::spawn(async move { device.change(Instant::now() - first, until).await });
    phase.send_replace(Phase::Ended);
    let request = wire.of_reader.recv().await.unwrap();
    wire.to_device
        .send_unicast(&request.npdu, &[])
        .await
        .unwrap();
    // Whoever waits for the points has them once, in the order in which they came.
    for _ in 0..100 {
        if wire.of_device.len() == 2 {
            break;
        }
        let next = tokio::spawn(points.clone().write_owned());
        sleep(Duration::from_millis(1)).await;
        drop(held);
        held = next.await.unwrap();
    }
    assert_eq!((counts.begun(), counts.made()), (1, 0));
    for expected in [Kind::Answers, Kind::Tells] {
        let frame = wire.of_device.recv().await.unwrap();
        assert_eq!(kind(&frame.npdu), expected);
        wire.to_reader.send_unicast(&frame.npdu, &[]).await.unwrap();
        sleep(soon).await;
    }
    let found = read.await.unwrap();
    assert_eq!((found.findings, found.changes), (vec![], vec![1]));
}

/// The last point of an answer is a meter, whose value stands before the two octets at the end. A position is a REAL.
#[tokio::test(start_paused = true)]
async fn one_wrong_value_in_an_answer_or_a_notification_is_found() {
    let mix = Mix::shipped().unwrap();
    for wrong in [Kind::Answers, Kind::Tells] {
        let mut is_done = false;
        let found = found(&mix, Duration::from_secs(400), PLENTY, |at, frame| {
            let present_value = frame.windows(4).position(|it| it == [0x09, 85, 0x2E, 0x44]);
            let place = match wrong {
                Kind::Answers => (frame.len() > 300).then_some(frame.len() - 3),
                _ => present_value.map(|place| place + 4),
            };
            if let Some(place) =
                place.filter(|_| at.as_secs() >= 60 && kind(frame) == wrong && !is_done)
            {
                frame[place] ^= 1;
                is_done = true;
            }
            true
        });
        let found = found.await.findings;
        assert!(
            found[0].starts_with("device 10001 at 127.0.0.1:47809 "),
            "{found:?}"
        );
        assert!(found[0].contains(" the reader got "), "{found:?}");
    }
}

/// From the 100th second on the device tells nothing more, or no longer grants a subscription, or no longer answers.
#[tokio::test(start_paused = true)]
async fn a_subscription_that_goes_silent_or_is_not_renewed_and_a_device_that_does_not_answer_are_found()
 {
    let mix = Mix::shipped().unwrap();
    let silent = "did not tell its subscriber the last value of ";
    let refused = "the subscription is refused: ";
    let (dead, unread) = (
        "does not answer the reader: ",
        "was not read at the beginning and at the end for 50 ",
    );
    for (lost, seconds, expected) in [
        (vec![Kind::Tells], 230, vec![silent]),
        (vec![Kind::Subscribes], 620, vec![refused, silent]),
        (
            vec![Kind::Read(50), Kind::Read(30)],
            230,
            vec![dead, unread],
        ),
    ] {
        let found = found(&mix, Duration::from_secs(seconds), PLENTY, |at, frame| {
            at.as_secs() < 100 || !lost.contains(&kind(frame))
        });
        let found = found.await.findings;
        for words in &expected {
            assert!(
                found.iter().any(|it| it.contains(words)),
                "{words}: {found:?}"
            );
        }
        let is_expected = |it: &String| expected.iter().any(|words| it.contains(words));
        assert!(found.iter().all(is_expected), "{found:?}");
    }
}

/// A device lets one client have 64 subscriptions.
#[tokio::test(start_paused = true)]
async fn each_subscription_that_a_device_refuses_is_found_once_and_the_other_points_are_read_all_the_same()
 {
    let mix = mix_of(70, "cov");
    let found = found(&mix, Duration::from_secs(500), PLENTY, |_, _| true)
        .await
        .findings;
    let refused = found
        .iter()
        .filter(|it| it.contains("the subscription is refused: "));
    assert_eq!((refused.count(), found.len()), (6, 7), "{found:?}");
    assert!(
        found[6].contains("the last value of 6 of its points, "),
        "{found:?}"
    );
}

/// What the reader found when `change` was done to each answer with values from the 20th second to the 390th of 400, or
/// to every one of the run.
async fn found_of_answers(is_for_ever: bool, change: impl Fn(&mut Vec<u8>)) -> Vec<String> {
    let mix = Mix::shipped().unwrap();
    let found = found(&mix, Duration::from_secs(400), PLENTY, |at, frame| {
        // The service of an answer is behind the type of the message and the number of the request.
        let has_values = kind(frame) == Kind::Answers && frame.get(4) == Some(&14);
        if has_values && (is_for_ever || (20..390).contains(&at.as_secs())) {
            change(frame);
        }
        true
    });
    found.await.findings
}

const NO_VALUE: &str = ": an answer to the reader has no value for it";
/// Where the first point of an answer begins, and what it takes there with its value, which is a REAL.
const FIRST: usize = 5;
const OF_A_POINT: usize = 16;

/// Once a point is a mistake, it is not told again.
#[tokio::test(start_paused = true)]
async fn a_point_that_answers_with_an_error_for_a_time_is_found() {
    let found = found_of_answers(false, |frame| {
        // Its value goes, and "device" and "operational problem" stand in its place.
        let value = FIRST + 8..FIRST + OF_A_POINT - 1;
        assert_eq!((frame[value.start], frame[value.end - 1]), (0x4E, 0x4F));
        frame.splice(value, [0x5E, 0x91, 2, 0x91, 25, 0x5F]);
    });
    let found = found.await;
    // The first temperature, and the first position in the one read of those between the beginning and the end.
    assert!(
        found.len() == 2 && found[0].ends_with(&format!(" ANALOG_INPUT,1{NO_VALUE}")),
        "{found:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn each_point_that_an_answer_leaves_out_for_a_time_is_found() {
    let found = found_of_answers(false, |frame| frame.truncate(FIRST + OF_A_POINT)).await;
    // The polled ones, and those that are read once between the beginning and the end. Each time the first is there.
    assert_eq!(
        (found.len(), found.iter().all(|it| it.ends_with(NO_VALUE))),
        (29 + 19, true),
        "{found:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_point_whose_values_come_under_the_name_of_another_object_or_property_is_found() {
    // The last octet of the object, and the property.
    for name in [FIRST + 4, FIRST + 7] {
        let found = found_of_answers(true, |frame| frame[name] ^= 0x40).await;
        let named = format!(" ANALOG_INPUT,1{NO_VALUE}");
        assert!(found.iter().any(|it| it.ends_with(&named)), "{found:?}");
        let unread = " at the end for 1 of its points, ANALOG_INPUT,1 ";
        assert!(found.last().unwrap().contains(unread), "{found:?}");
    }
}

/// Each of the 50 subscriptions brings a notification at once, and there is room for two.
#[tokio::test(start_paused = true)]
async fn many_subscriptions_in_one_moment_need_no_room_for_all_of_their_notifications() {
    let mix = mix_of(50, "cov");
    let found = found(&mix, Duration::from_millis(1), 2, |_, _| true).await;
    assert_eq!(found.findings, [""; 0]);
}

/// Each second 16 points tell a change. There is room for two, and they are looked at ten times.
#[tokio::test(start_paused = true)]
async fn a_notification_that_the_reader_had_no_room_for_is_found() {
    let mix = mix_that_changes_every(1);
    let found = found(&mix, Duration::from_secs(10), 2, |_, _| true)
        .await
        .findings;
    assert!(
        found[0].starts_with("the reader did not keep up, and missed "),
        "{found:?}"
    );
}

/// The notifications of 25 seconds and the answer with the last values come in one moment.
#[tokio::test(start_paused = true)]
async fn what_was_told_before_an_answer_came_is_looked_at_before_it_so_each_change_counts_once() {
    let mix = mix_of(50, "cov");
    let (mut device, mut wire, reading) = parts(&mix, PLENTY).await;
    let (phase, told) = watch::channel(Phase::Runs);
    let read = tokio::spawn(reading.read_until_the_end(told));
    let _ = timeout(Duration::from_millis(1), wire.pass(|_| true)).await;
    let (_end, until) = watch::channel(Duration::from_secs(25));
    let made = device.change(Instant::now(), until).await.unwrap();
    phase.send_replace(Phase::Ended);
    let request = wire.of_reader.recv().await.unwrap();
    wire.to_device
        .send_unicast(&request.npdu, &[])
        .await
        .unwrap();
    // The clock goes on when nobody has anything to do any more, so the answer is there then.
    sleep(Duration::from_millis(1)).await;
    assert_eq!(wire.of_device.len() as u64, made.changes[0] + 1);
    let found = tokio::select! {
        found = read => found.unwrap(),
        () = wire.pass(|_| true) => panic!("the wire ended"),
    };
    assert_eq!((found.findings, found.changes), (vec![], made.changes));
}

#[tokio::test]
async fn a_reader_that_panics_or_does_not_end_is_an_error_and_not_a_run_without_findings() {
    let ends = async |ended: Result<Ended, String>| {
        let (phase, _told) = watch::channel(Phase::Runs);
        let ended = ended.unwrap();
        Reader { phase, ended }.end().await.unwrap_err()
    };
    let panics = on_a_thread(async || panic!("as the test wants it"));
    assert_eq!(ends(panics).await, "the reader failed: it panicked");
    // The minute that it has goes by at once.
    tokio::time::pause();
    let hangs = on_a_thread(async || pending().await);
    let ended = timeout(ENDS_WITHIN * 2, ends(hangs)).await;
    assert_eq!(ended.unwrap(), "the reader does not come to its end");
}
