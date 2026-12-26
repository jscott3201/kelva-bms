//! What the service manager hears of a whole node: of its start, and of a look at the clock that hangs.

use std::cell::Cell;
use std::pin::pin;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use kelva_drivers::bacnet::InvalidSettings;
use tokio::select;
use tokio::sync::watch;
use tokio::task::yield_now;
use tokio::time::{Instant, advance};

use super::building::{Building, Listener, Running, SECOND, System, until};
use crate::node::service_manager::tests::{PING, PING_OF_A_STOP, READY, STEP, STOPPING};
use crate::node::start::LONGEST_STEP;
use crate::node::supervisor::tests::blocked_workers::Site;
use crate::node::supervisor::tests::hanging::wait_until;
use crate::node::{NotStarted, StartFailed, Why};

/// What a question asks for: 10 seconds and 5 more.
const QUESTION: &str = "EXTEND_TIMEOUT_USEC=15000000";

/// The next look at the clock hangs until what this gives is dropped. The second one is told when it does.
fn look_that_hangs(system: &System) -> (Sender<()>, Receiver<()>) {
    let ((lets_go, held), (tell, told)) = (channel::<()>(), channel());
    system.after_an_answer(move || {
        let _ = tell.send(());
        let _ = held.recv();
    });
    (lets_go, told)
}

/// A building whose nodes this service manager starts.
async fn building() -> (Building, Listener) {
    let mut building = Building::new().await;
    let listener = Listener::in_folder(&building.folder);
    building.manager = listener.manager();
    (building, listener)
}

/// Runs `start`, and gives what the service manager has heard of it, too. It is read all the time, so it is never full.
async fn listen_to(
    listener: &Listener,
    start: impl Future<Output = Result<Running, NotStarted>>,
) -> (Result<Running, NotStarted>, Vec<String>) {
    let (mut start, mut heard) = (pin!(start), Vec::new());
    loop {
        let started = select! {
            biased;
            started = &mut start => Some(started),
            () = yield_now() => None,
        };
        heard.extend(listener.take());
        if let Some(started) = started {
            return (started, heard);
        }
    }
}

/// The module `node` names the steps and the questions.
#[tokio::test(start_paused = true)]
async fn a_start_asks_for_the_time_of_each_step_and_says_that_it_is_ready_once_after_the_last_one()
{
    let (building, listener) = building().await;
    let (started, mut heard) = listen_to(&listener, building.try_start("first")).await;
    let mut expected = [STEP; 20];
    // Who has set the time zone, and who has decided what feeds the rule.
    (expected[5], expected[12]) = (QUESTION, QUESTION);
    until("the node pings", || {
        heard.extend(listener.take());
        heard.len() >= 22
    })
    .await;
    assert_eq!(heard[..20], expected);
    assert_eq!(heard[20], READY);
    assert!(heard[21..].iter().all(|text| text == PING), "{heard:?}");
    let stopped = started.unwrap().node.stop().await;
    let mut heard = Vec::new();
    until("the stop is announced", || {
        heard.extend(listener.take());
        heard.last().is_some_and(|last| last != PING)
    })
    .await;
    let _last = stopped.process_ends();
    heard.extend(listener.take());
    let stops = heard.iter().position(|text| text != PING).unwrap();
    assert_eq!(heard[stops], STOPPING);
    let mut rest = heard[stops + 1..].iter();
    assert!(rest.all(|text| text == PING_OF_A_STOP), "{heard:?}");
    // The thread of the supervisor still looks.
    thread::sleep(5 * SECOND / 2);
    assert_eq!(listener.take(), [""; 0]);
}

/// The store and the loader run by then. A driver that does not start ends it, or somebody asks for a stop.
#[tokio::test(start_paused = true)]
async fn a_start_that_is_refused_or_broken_off_is_a_stop_and_never_says_that_it_is_ready() {
    for is_asked in [false, true] {
        let (building, listener) = building().await;
        let (ask, asked) = watch::channel(false);
        let (asks, connects) = (ask.clone(), building.connect());
        let connect = move |port, settings, clock, heartbeat| {
            asks.send_replace(is_asked);
            let driver = connects(port, settings, clock, heartbeat);
            driver.and_then(|driver| match is_asked {
                true => Ok(driver),
                false => Err(InvalidSettings::DeviceInstance(u32::MAX)),
            })
        };
        let start = building.start_with("first", connect, ask, asked);
        let (started, mut heard) = listen_to(&listener, start).await;
        let refused = started.err().unwrap();
        assert_eq!(matches!(refused.why, StartFailed::Asked), is_asked);
        until("the stop is announced", || {
            heard.extend(listener.take());
            heard.iter().any(|text| text == STOPPING)
        })
        .await;
        let stops = heard.iter().position(|text| text == STOPPING).unwrap();
        // The table of the recorder is the last step before the driver.
        assert_eq!(stops, 15, "{heard:?}");
        assert!(
            heard[..stops]
                .iter()
                .all(|text| [STEP, QUESTION].contains(&&**text))
        );
        assert!(heard[stops + 1..].iter().all(|text| text == PING_OF_A_STOP));
    }
}

/// The step at the disk that the look belongs to has its limit all the same.
#[tokio::test(start_paused = true)]
async fn a_first_look_at_the_clock_that_hangs_ends_the_start_and_the_message_names_the_clock() {
    let (building, listener) = building().await;
    let (lets_go, hangs) = look_that_hangs(&building.system);
    let (is_over, began) = (Cell::new(false), Instant::now());
    // A thread that hangs keeps Tokio's clock from going on by itself.
    let time_goes_on = async {
        while hangs.try_recv().is_err() && !is_over.get() {
            yield_now().await;
        }
        while !is_over.get() {
            advance(SECOND / 10).await;
        }
    };
    let start = async {
        let started = listen_to(&listener, building.try_start("first")).await;
        is_over.set(true);
        started
    };
    let ((started, heard), ()) = tokio::join!(start, time_goes_on);
    assert!(began.elapsed() >= LONGEST_STEP);
    let refused = started.err().unwrap();
    assert!(matches!(refused.why, StartFailed::Clock), "{refused:?}");
    let told = refused.to_string();
    assert_eq!(told, "the clock of the system did not answer in time");
    // It is the seventh step, after the first question.
    let asked = heard.iter().filter(|text| *text == STEP).count();
    assert_eq!(asked, 7, "{heard:?}");
    drop(lets_go);
}

/// It has the lock of the parts, so the stop does not begin either. Nothing is built for that case.
#[test]
fn a_look_at_the_clock_that_hangs_ends_all_messages_also_when_a_stop_is_asked_for_meanwhile() {
    let (site, running) = Site::new(2);
    let Running { mut node, ask, .. } = running;
    let (lets_go, hangs) = look_that_hangs(&site.building.system);
    node.parts.supervisor.looker().look_now();
    hangs.recv_timeout(30 * SECOND).unwrap();
    site.listener.take();
    let stopped = thread::scope(|scope| {
        let stops = scope.spawn(|| {
            site.core.runtime.block_on(async {
                assert_eq!(node.until_it_is_to_stop().await, Why::Asked);
                node.stop().await
            })
        });
        ask.send_replace(true);
        thread::sleep(3 * SECOND);
        assert_eq!(site.listener.take(), [""; 0]);
        drop(lets_go);
        stops.join().unwrap()
    });
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
    let mut heard = Vec::new();
    wait_until("the stop is announced", || {
        heard.extend(site.listener.take());
        !heard.is_empty()
    });
    assert_eq!(heard[0], STOPPING);
}
