use std::cell::RefCell;
use std::rc::Rc;
use std::time::UNIX_EPOCH;

use super::*;
use crate::clock::MonotonicTime;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

/// 08:00 on 15 January 2027.
fn morning() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// What a case that fails says.
fn said(result: Result<(), Failure>) -> String {
    result.unwrap_err().to_string()
}

// A value that gets stale: the example in the documentation of the module, with the same text. A doctest of
// this crate alone is built without the feature and leaves that one out. Its failure is checked here too.

/// Keeps the last answer of a sensor, and says whether it is still good.
struct Sensor {
    clock: Clock,
    stale_after: Duration,
    last: Option<(f64, MonotonicTime)>,
}

#[derive(Debug, PartialEq)]
enum Reading {
    Fresh(f64),
    Stale(f64),
}
use Reading::{Fresh, Stale};

impl UnderTest for Sensor {
    type Stored = Duration;
    /// What the sensor answers whenever it is polled. `None` is no answer.
    type Inputs = Option<f64>;
    type Output = Reading;

    fn start(stale_after: Duration, clock: Clock) -> Self {
        Self {
            clock,
            stale_after,
            last: None,
        }
    }

    fn stop(self) -> Duration {
        self.stale_after
    }

    fn step(&mut self, answer: &mut Option<f64>) -> Option<Reading> {
        let now = self.clock.now().monotonic();
        if let Some(value) = *answer {
            self.last = Some((value, now));
        }
        let (value, arrived) = self.last?;
        let age = now.checked_duration_since(arrived);
        let is_fresh = age.is_some_and(|age| age < self.stale_after);
        Some(if is_fresh { Fresh(value) } else { Stale(value) })
    }
}

fn answers(value: f64) -> impl FnOnce(&mut Option<f64>) {
    move |answer| *answer = Some(value)
}

fn falls_silent(answer: &mut Option<f64>) {
    *answer = None;
}

fn a_sensor_that_falls_silent(stale_after: Duration) -> Result<(), Failure> {
    let rows = [
        at_once().expect_nothing(),
        after(5 * SECOND).set(answers(21.5)).expect(Fresh(21.5)),
        after(14 * SECOND).set(falls_silent).expect(Fresh(21.5)),
        after(SECOND).expect(Stale(21.5)).because("silent for 15 s"),
        after(3600 * SECOND).expect(Stale(21.5)),
        after(5 * SECOND).set(answers(20.0)).expect(Fresh(20.0)),
    ];
    run::<Sensor>(morning(), stale_after, rows)
}

#[test]
fn a_silent_sensor_goes_stale_at_its_limit_and_comes_back_with_an_answer() -> Result<(), Failure> {
    a_sensor_that_falls_silent(15 * SECOND)
}

// A command that ends: an order is given once, and what is stored outlives a restart.

/// A light that somebody turns on for two hours.
struct Light {
    clock: Clock,
    order: Option<Order>,
}

/// When an order ends, and the civil time it was given at.
type Order = (MonotonicTime, SystemTime);

#[derive(Debug, PartialEq)]
enum Lamp {
    Off,
    OnSince(SystemTime),
}
use Lamp::{Off, OnSince};

/// Whether somebody presses the button.
type Pressed = Option<()>;

impl UnderTest for Light {
    type Stored = Option<Order>;
    type Inputs = Pressed;
    type Output = Lamp;

    fn start(order: Option<Order>, clock: Clock) -> Self {
        Self { clock, order }
    }

    fn stop(self) -> Option<Order> {
        self.order
    }

    fn step(&mut self, pressed: &mut Pressed) -> Option<Lamp> {
        let now = self.clock.now();
        if pressed.take().is_some() {
            self.order = Some((now.monotonic().saturating_add(2 * HOUR), now.civil()));
        }
        self.order.take_if(|(ends, _)| now.monotonic() >= *ends);
        Some(self.order.map_or(Off, |(_, given)| OnSince(given)))
    }
}

fn press(button: &mut Pressed) {
    *button = Some(());
}

#[test]
fn a_civil_clock_that_is_set_moves_what_is_labelled_and_not_what_is_measured() -> Result<(), Failure>
{
    let (eight, nine, ten) = (morning(), morning() + HOUR, morning() + 2 * HOUR);
    let rows = [
        at_once().expect(Off),
        at_once().set(press).expect(OnSince(eight)),
        after(HOUR).set_civil(ten).expect(OnSince(eight)),
        after(59 * MINUTE).expect(OnSince(eight)),
        after(MINUTE).expect(Off).because("two hours have passed"),
        // It is 11:00 on the clock, and somebody sets it back to where it belongs.
        at_once().set(press).expect(OnSince(ten + HOUR)),
        at_once().set_civil(ten).expect(OnSince(ten + HOUR)),
        after(119 * MINUTE).expect(OnSince(ten + HOUR)),
        after(MINUTE).expect(Off),
        at_once().set_civil(nine).set(press).expect(OnSince(nine)),
    ];
    run::<Light>(eight, None, rows)
}

#[test]
fn a_command_that_is_stored_ends_on_time_over_a_restart() -> Result<(), Failure> {
    let rows = [
        at_once().set(press).expect(OnSince(morning())),
        after(HOUR).restart().expect(OnSince(morning())),
        after(59 * MINUTE).expect(OnSince(morning())),
        after(MINUTE).expect(Off),
        at_once().set(press).expect(OnSince(morning() + 2 * HOUR)),
        after(3 * HOUR).restart().expect(Off),
    ];
    run::<Light>(morning(), None, rows)
}

// A delay, which a restart begins again when it is only in memory.

/// The alarm of a fan that stands although it should run: after 30 s of that.
struct FanAlarm {
    clock: Clock,
    stands_since: Option<MonotonicTime>,
    disk: Disk,
}

/// Where the alarm keeps since when the fan stands.
#[derive(Clone, Copy)]
enum Disk {
    Unused,
    Holds(Option<MonotonicTime>),
}

/// Both are off at first.
#[derive(Default)]
struct Fan {
    command: bool,
    status: bool,
}

#[derive(Debug, PartialEq)]
enum Alarm {
    Quiet,
    Raised,
}
use Alarm::{Quiet, Raised};

impl UnderTest for FanAlarm {
    type Stored = Disk;
    type Inputs = Fan;
    type Output = Alarm;

    fn start(disk: Disk, clock: Clock) -> Self {
        let stands_since = match disk {
            Disk::Unused => None,
            Disk::Holds(since) => since,
        };
        Self {
            clock,
            stands_since,
            disk,
        }
    }

    fn stop(self) -> Disk {
        self.disk
    }

    fn step(&mut self, fan: &mut Fan) -> Option<Alarm> {
        let now = self.clock.now().monotonic();
        self.stands_since = if fan.command && !fan.status {
            self.stands_since.or(Some(now))
        } else {
            None
        };
        if let Disk::Holds(since) = &mut self.disk {
            *since = self.stands_since;
        }
        let stands_for = self
            .stands_since
            .and_then(|since| now.checked_duration_since(since));
        Some(match stands_for {
            Some(time) if time >= 30 * SECOND => Raised,
            _ => Quiet,
        })
    }
}

fn command(on: bool) -> impl FnOnce(&mut Fan) {
    move |fan| fan.command = on
}

fn status(on: bool) -> impl FnOnce(&mut Fan) {
    move |fan| fan.status = on
}

#[test]
fn a_delay_trips_on_the_row_that_completes_it_and_begins_again_after_a_good_one()
-> Result<(), Failure> {
    let rows = [
        at_once().expect(Quiet),
        after(HOUR).set(command(true)).expect(Quiet),
        after(29 * SECOND).expect(Quiet),
        after(SECOND).set(status(true)).expect(Quiet),
        after(HOUR).set(status(false)).expect(Quiet),
        after(29 * SECOND).expect(Quiet),
        after(SECOND).expect(Raised),
        after(HOUR).expect(Raised),
        after(SECOND).set(command(false)).expect(Quiet),
    ];
    run::<FanAlarm>(morning(), Disk::Unused, rows)
}

#[test]
fn a_restart_begins_a_delay_in_memory_again_and_goes_on_with_one_that_is_stored() {
    // The fan is still commanded on after the restart, although no row says so again.
    let restart_after_20_s = |at_30_s| {
        [
            at_once().set(command(true)).expect(Quiet),
            after(20 * SECOND).restart().expect(Quiet),
            after(10 * SECOND).expect(at_30_s),
            after(20 * SECOND).expect(Raised),
        ]
    };
    run::<FanAlarm>(morning(), Disk::Unused, restart_after_20_s(Quiet)).unwrap();
    run::<FanAlarm>(morning(), Disk::Holds(None), restart_after_20_s(Raised)).unwrap();
}

// An input that is held while its device reports a fault, and given up after five minutes.

struct HeldInput {
    clock: Clock,
    good: Option<(f64, MonotonicTime)>,
}

/// What a device says of its sensor.
#[derive(Default)]
struct Device {
    value: f64,
    in_fault: bool,
}

#[derive(Debug, PartialEq)]
enum Input {
    Live(f64),
    Held(f64),
    Missing,
}
use Input::{Held, Live, Missing};

impl UnderTest for HeldInput {
    type Stored = ();
    type Inputs = Device;
    type Output = Input;

    fn start((): (), clock: Clock) -> Self {
        Self { clock, good: None }
    }

    fn stop(self) {}

    fn step(&mut self, device: &mut Device) -> Option<Input> {
        let now = self.clock.now().monotonic();
        if !device.in_fault {
            self.good = Some((device.value, now));
            return Some(Live(device.value));
        }
        let held = self.good.filter(|(_, since)| {
            now.checked_duration_since(*since)
                .is_some_and(|age| age < 5 * MINUTE)
        });
        Some(held.map_or(Missing, |(value, _)| Held(value)))
    }
}

fn shows(value: f64) -> impl FnOnce(&mut Device) {
    move |device| device.value = value
}

fn fails(device: &mut Device) {
    device.in_fault = true;
}

fn recovers(device: &mut Device) {
    device.in_fault = false;
}

#[test]
fn an_input_is_held_through_a_fault_and_comes_back_after_it() -> Result<(), Failure> {
    let rows = [
        at_once().set(shows(21.5)).expect(Live(21.5)),
        after(MINUTE).set(fails).expect(Held(21.5)),
        after(MINUTE).set(shows(850.0)).expect(Held(21.5)),
        after(MINUTE).set(shows(22.0)).expect(Held(21.5)),
        after(MINUTE).set(recovers).expect(Live(22.0)),
        after(MINUTE).set(fails).expect(Held(22.0)),
        after(4 * MINUTE).expect(Missing).because("five minutes"),
        after(HOUR).set(recovers).expect(Live(22.0)),
        after(MINUTE).set(fails).expect(Held(22.0)),
        at_once().restart().expect(Missing),
    ];
    run::<HeldInput>(morning(), (), rows)
}

// What the kit does with the rows.

/// Writes down what the kit does with it, and when. Gives the sum of the numbers it was sent, when there is one.
struct Diary {
    clock: Clock,
    lines: Lines,
}

type Lines = Rc<RefCell<Vec<String>>>;

impl Diary {
    fn write(&self, what: &str) {
        let now = self.clock.now();
        let time = now.monotonic().since_origin();
        let line = format!("{what} at {time:?}, {}", utc::text(now.civil()));
        self.lines.borrow_mut().push(line);
    }
}

impl UnderTest for Diary {
    type Stored = Lines;
    type Inputs = Vec<u32>;
    type Output = u32;

    fn start(lines: Lines, clock: Clock) -> Self {
        let diary = Self { clock, lines };
        diary.write("start");
        diary
    }

    fn stop(self) -> Lines {
        self.write("stop");
        self.lines
    }

    fn step(&mut self, numbers: &mut Vec<u32>) -> Option<u32> {
        self.write(&format!("step {numbers:?}"));
        numbers.iter().copied().reduce(|sum, number| sum + number)
    }
}

fn send(number: u32) -> impl FnOnce(&mut Vec<u32>) {
    move |numbers| numbers.push(number)
}

#[test]
fn a_row_moves_the_clock_then_restarts_then_sets_the_inputs_and_then_steps_once() {
    let lines = Lines::default();
    let rows = [
        at_once().expect_nothing(),
        // Written the other way round than it happens.
        after(SECOND)
            .set(send(1))
            .restart()
            .set_civil(morning() - HOUR)
            .set(send(2))
            .expect(3),
        after(SECOND).set(send(3)).expect(6),
        at_once().expect(6),
    ];
    run::<Diary>(morning(), lines.clone(), rows).unwrap();
    assert_eq!(
        *lines.borrow(),
        [
            "start at 0ns, 2027-01-15T08:00:00Z",
            "step [] at 0ns, 2027-01-15T08:00:00Z",
            "stop at 1s, 2027-01-15T07:00:00Z",
            "start at 1s, 2027-01-15T07:00:00Z",
            "step [1, 2] at 1s, 2027-01-15T07:00:00Z",
            "step [1, 2, 3] at 2s, 2027-01-15T07:00:01Z",
            "step [1, 2, 3] at 2s, 2027-01-15T07:00:01Z",
        ]
    );
}

#[test]
fn a_case_stops_at_its_first_failing_row_and_says_which_one_it_is() {
    assert_eq!(
        said(a_sensor_that_falls_silent(20 * SECOND)),
        "\
Row 4 of 6, counted from 1, is not as expected. The rows after it did not run.
  because:    silent for 15 s
  case time:  20s
  civil time: 2027-01-15T08:00:20Z
  expected:   Stale(21.5)
  actual:     Fresh(21.5)"
    );

    let lines = Lines::default();
    let rows = [
        at_once().set(send(1)).expect(1),
        at_once().expect(2),
        at_once().expect(3),
    ];
    assert!(run::<Diary>(morning(), lines.clone(), rows).is_err());
    // The start and two steps.
    assert_eq!(lines.borrow().len(), 3);
}

#[test]
fn a_failing_row_tells_both_clocks_as_they_stand() {
    let rows = [
        after(HOUR).set_civil(morning() - HOUR).expect_nothing(),
        after(MINUTE + Duration::from_nanos(1)).expect(7),
    ];
    assert_eq!(
        said(run::<Diary>(morning(), Lines::default(), rows)),
        "\
Row 2 of 2, counted from 1, is not as expected.
  case time:  3660.000000001s
  civil time: 2027-01-15T07:01:00.000000001Z
  expected:   7
  actual:     nothing"
    );
}

#[test]
fn a_row_that_expects_nothing_fails_when_something_comes_out() {
    let rows = [at_once().set(send(1)).expect_nothing()];
    let said = said(run::<Diary>(morning(), Lines::default(), rows));
    assert!(said.starts_with("Row 1 of 1, "), "{said}");
    let end = "  expected:   nothing\n  actual:     1";
    assert!(said.ends_with(end), "{said}");
}

#[test]
fn a_case_without_a_row_fails() {
    let failure = run::<Diary>(morning(), Lines::default(), []).unwrap_err();
    assert_eq!(
        failure.to_string(),
        "The case has no row, so it tests nothing."
    );
    // A test that unwraps a result, or gives it back, prints this one.
    assert_eq!(format!("{failure:?}"), failure.to_string());
}

#[test]
fn a_civil_time_is_told_as_its_date_and_time_in_utc() {
    // The seconds since 1970, as `date -u` gives them for these dates.
    let after_1970 = [
        (0, "1970-01-01T00:00:00Z"),
        (951_782_399, "2000-02-28T23:59:59Z"),
        (951_782_400, "2000-02-29T00:00:00Z"),
        (951_868_800, "2000-03-01T00:00:00Z"),
        (1_798_761_599, "2026-12-31T23:59:59Z"),
        (1_798_761_600, "2027-01-01T00:00:00Z"),
        (1_835_395_200, "2028-02-29T00:00:00Z"),
        (4_107_542_400, "2100-03-01T00:00:00Z"),
    ];
    for (seconds, expected) in after_1970 {
        assert_eq!(
            utc::text(UNIX_EPOCH + Duration::from_secs(seconds)),
            expected
        );
    }
    // A clock that was never set can stand before 1970.
    let half = Duration::from_millis(500);
    assert_eq!(
        utc::text(UNIX_EPOCH - half),
        "1969-12-31T23:59:59.500000000Z"
    );
    assert_eq!(utc::text(UNIX_EPOCH - 24 * HOUR), "1969-12-31T00:00:00Z");
}
