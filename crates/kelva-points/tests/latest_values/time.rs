//! When a value arrived, what is refused as too old or too early, and the order of samples.

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::{Moment, MonotonicTime, SimulatedClock};
use kelva_points::sample::{BadCause, Value};
use kelva_points::table::{Intake, LastValue, NotTaken, PointState, Quality};
use kelva_points::text::FieldText;
use proptest::collection::vec;
use proptest::prelude::*;

use crate::support::{SECOND, STALE_AFTER, START, TEMPERATURE, Table, id, point, polled, start};

const HOUR: Duration = Duration::from_secs(3600);

#[test]
fn a_step_of_the_civil_clock_changes_no_age_and_no_quality() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.clock.advance(SECOND);
    for civil in [
        UNIX_EPOCH,
        start() - HOUR * 24 * 365,
        start() + HOUR * 24 * 365,
    ] {
        table.clock.set_civil(civil);
        let reading = table.read();
        assert_eq!(
            reading.state(),
            PointState::Ok {
                value: &Value::Number(13.0),
                age: SECOND,
            }
        );
        assert_eq!(reading.arrival().unwrap().stamp.time, start());
    }
    // Set back to before the sample, the clock does not make an old value fresh.
    table.clock.advance(STALE_AFTER);
    table.clock.set_civil(start());
    assert_eq!(table.quality(), Quality::Stale);
}

#[test]
fn a_civil_clock_set_back_makes_no_sample_outdated() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.clock.advance(SECOND);
    table.clock.set_civil(start() - HOUR);
    table.take_number(14.0);
    let reading = table.read();
    assert_eq!(reading.quality(), Quality::Ok);
    assert_eq!(reading.arrival().unwrap().stamp.time, start() - HOUR);
}

#[test]
fn a_sample_that_waited_in_a_queue_is_as_old_as_it_is() {
    let table = Table::with_temperature();
    let queued = table.number(13.0);
    table.clock.advance(STALE_AFTER - SECOND);
    table.take(queued.clone());
    let reading = table.read();
    assert_eq!(
        reading.state(),
        PointState::Ok {
            value: &Value::Number(13.0),
            age: STALE_AFTER - SECOND,
        }
    );
    let arrival = reading.arrival().unwrap();
    assert_eq!(arrival.stamp.time, queued.arrived.civil());
    assert_eq!(arrival.received, queued.arrived.monotonic());
}

#[test]
fn a_sample_that_waited_past_its_stale_after_is_stale_when_it_is_taken_in() {
    let table = Table::with_temperature();
    let queued = table.number(13.0);
    table.clock.advance(HOUR);
    table.take(queued);
    assert_eq!(
        table.read().state(),
        PointState::Stale {
            last: Some(LastValue {
                value: &Value::Number(13.0),
                age: Some(HOUR),
            }),
        }
    );
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 1);
}

/// What point 1 shows, with the sequence number of its sample.
fn shown(table: &Table) -> (String, Option<u64>) {
    let reading = table.read();
    let sequence = reading.arrival().map(|arrival| arrival.stamp.sequence);
    (format!("{:?}", reading.state()), sequence)
}

/// Both things that can be said of a point, said of point 1 at `at`, give `expected` and change
/// nothing.
fn refuses(table: &Table, at: Moment, expected: NotTaken) {
    let before = shown(table);
    let mut observation = table.number(99.0);
    observation.arrived = at;
    assert_eq!(table.intake.take(id(1), observation), Err(expected));
    let mark = table
        .intake
        .mark_down(id(1), FieldText::new("no answer"), at);
    assert_eq!(mark, Err(expected));
    assert_eq!(shown(table), before);
}

#[test]
fn what_is_older_than_the_sample_that_is_there_is_refused() {
    let table = Table::with_temperature();
    table.clock.advance(SECOND);
    let older = table.now();
    table.clock.advance(Duration::from_nanos(1));
    for value in [13.0, f64::NAN] {
        table.take_number(value);
        refuses(&table, older, NotTaken::Outdated(id(1)));
    }
    // The refused ones used no number: these two are the first and the second.
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 2);
}

#[test]
fn what_is_older_than_the_down_mark_that_is_there_is_refused() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    let before = table.now();
    table.clock.advance(SECOND);
    table.mark_down("no answer to 3 requests");
    refuses(&table, before, NotTaken::Outdated(id(1)));
    assert_eq!(table.quality(), Quality::Down);
}

#[test]
fn a_sample_from_before_the_point_was_disabled_does_not_come_back_when_it_is_enabled() {
    let table = Table::with_temperature();
    table.clock.advance(SECOND);
    let queued = table.number(13.0);
    table.intake.set_enabled(id(1), false).unwrap();
    table.clock.advance(SECOND);
    let while_disabled = table.number(13.0);
    table.clock.advance(SECOND);
    table.intake.set_enabled(id(1), true).unwrap();

    // A down mark from before the enabling is not refused for that, and the enabling tests have it.
    for old in [queued, while_disabled] {
        let refused = Err(NotTaken::Outdated(id(1)));
        assert_eq!(table.intake.take(id(1), old), refused);
        assert_eq!(table.read().state(), PointState::NeverRead);
        assert_eq!(table.read().arrival(), None);
    }
    table.take_number(14.0);
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 1);
}

#[test]
fn a_sample_from_before_the_table_was_made_is_refused() {
    let clock = SimulatedClock::starting_at(start());
    let before = clock.clock().now();
    clock.advance(SECOND);
    let intake = Intake::new([point(1, TEMPERATURE)], clock.clock(), START).unwrap();
    let observation = polled(Value::Number(13.0), before);
    assert_eq!(
        intake.take(id(1), observation),
        Err(NotTaken::Outdated(id(1)))
    );
}

#[test]
fn what_comes_at_one_instant_is_taken_in_the_order_it_is_handed_over() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.mark_down("no answer");
    assert_eq!(table.quality(), Quality::Down);
    table.take_number(14.0);
    table.take_number(15.0);
    assert_eq!(
        table.read().state(),
        PointState::Ok {
            value: &Value::Number(15.0),
            age: Duration::ZERO,
        }
    );
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 3);
}

#[test]
fn a_time_that_has_not_come_yet_is_refused_and_becomes_no_age() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    // A clock that began with the table's and runs ahead of it.
    let ahead = SimulatedClock::starting_at(start());
    ahead.advance(Duration::from_nanos(1));
    refuses(&table, ahead.clock().now(), NotTaken::AfterNow(id(1)));
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn samples_at_one_civil_time_are_kept_apart_by_one_counter_for_all_points() {
    let table = Table::new([point(1, TEMPERATURE), point(2, TEMPERATURE)]);
    let mut stamps = Vec::new();
    for number_of_point in [1, 2, 2, 1] {
        table.clock.advance(SECOND);
        // The clock is set back before every sample, and the counter does not follow it.
        table.clock.set_civil(start());
        let id = id(number_of_point);
        table.intake.take(id, table.number(13.0)).unwrap();
        let reading = table.latest.read(id).unwrap();
        stamps.push(reading.arrival().unwrap().stamp);
    }
    let sequences: Vec<_> = stamps.iter().map(|stamp| stamp.sequence).collect();
    assert_eq!(sequences, [1, 2, 3, 4]);
    for stamp in stamps {
        assert_eq!((stamp.time, stamp.start), (start(), START));
    }
}

#[test]
fn a_sequence_number_follows_the_intake_and_not_the_time_of_arrival() {
    let table = Table::new([point(1, TEMPERATURE), point(2, TEMPERATURE)]);
    let early = table.number(13.0);
    table.clock.advance(SECOND);
    let late = table.number(14.0);
    table.intake.take(id(2), late).unwrap();
    table.intake.take(id(1), early).unwrap();
    let stamp = |number| {
        let reading = table.latest.read(id(number)).unwrap();
        reading.arrival().unwrap().stamp
    };
    assert!(stamp(1).time < stamp(2).time);
    assert_eq!((stamp(1).sequence, stamp(2).sequence), (2, 1));
}

#[test]
fn only_a_sample_uses_up_a_sequence_number() {
    let mut disabled = point(2, TEMPERATURE);
    disabled.enabled = false;
    let table = Table::new([point(1, TEMPERATURE), disabled]);
    table.take_number(13.0);

    table.intake.take(id(2), table.number(13.0)).unwrap_err();
    table.intake.take(id(3), table.number(13.0)).unwrap_err();
    table.mark_down("no answer");
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 1);

    // A refused value is a sample: something came in.
    table.take_number(f64::NAN);
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 2);
}

/// One thing that happens to a point or to its clocks. `when` picks one of the moments there have
/// been, and `reason` one of [`REASONS`].
#[derive(Clone, Copy, Debug)]
enum Event {
    Sample { number: f64, when: When },
    Down { when: When, reason: usize },
    Enable(bool),
    Pass(Duration),
    SetCivil(u32),
}

/// Which of the moments there have been something is from.
#[derive(Clone, Copy, Debug)]
enum When {
    /// Counted back from the newest.
    Ago(usize),
    /// Counted back from the last one before the point was enabled last, or from the table's start
    /// when there is none: what was found before the enabling and comes after it.
    BeforeEnabling(usize),
}

/// What a driver may say of a device that does not answer.
const REASONS: [&str; 3] = [
    "the device did not answer 3 requests in a row",
    "another device was found at the device's address",
    "there is no route to the device",
];

fn event() -> impl Strategy<Value = Event> {
    // Mostly now, and at times from before, the enabling among them.
    let when = || {
        prop_oneof![
            3 => Just(When::Ago(0)),
            2 => (0..4_usize).prop_map(When::Ago),
            2 => (0..3_usize).prop_map(When::BeforeEnabling),
        ]
    };
    let number = prop_oneof![3 => -40.0..80.0, 1 => Just(f64::NAN)];
    prop_oneof![
        4 => (number, when()).prop_map(|(number, when)| Event::Sample { number, when }),
        2 => (when(), 0..REASONS.len()).prop_map(|(when, reason)| Event::Down { when, reason }),
        2 => any::<bool>().prop_map(Event::Enable),
        3 => (0..20_u64).prop_map(|seconds| Event::Pass(Duration::from_secs(seconds))),
        1 => any::<u32>().prop_map(Event::SetCivil),
    ]
}

/// What a point must show, kept in seconds and plain values. Times count from the table's start.
#[derive(Default)]
struct Expected {
    now: Duration,
    disabled: bool,
    /// The bound of a sample.
    as_of: Duration,
    /// The bound of a down mark: the newest word of the device.
    heard: Duration,
    /// The down mark, when it was found and the number of its reason. It stays while the point is
    /// disabled.
    down: Option<(Moment, Duration, usize)>,
    /// When the last sample arrived, and whether it was good.
    last: Option<(Duration, bool)>,
    good: Option<(Value, Duration)>,
    sequence: u64,
    /// The sequence number of the last sample.
    shown: Option<u64>,
}

impl Expected {
    /// What the table answers to a sample that arrived at `at`, and what it knows afterwards.
    fn sample(&mut self, number: f64, at: Duration) -> Result<(), NotTaken> {
        let answer = if self.disabled {
            Err(NotTaken::Disabled(id(1)))
        } else if at < self.as_of {
            Err(NotTaken::Outdated(id(1)))
        } else {
            Ok(())
        };
        if answer.is_ok() {
            self.sequence += 1;
            self.shown = Some(self.sequence);
            self.as_of = at;
            self.heard = at;
            self.down = None;
            self.last = Some((at, number.is_finite()));
            if number.is_finite() {
                self.good = Some((Value::Number(number), at));
            }
        } else {
            // The value is not wanted, but the device answered.
            self.down = self.down.filter(|&(_, found, _)| found > at);
            self.heard = self.heard.max(at);
            self.as_of = self.as_of.max(self.heard);
        }
        answer
    }

    /// What the table answers to a down mark found at `at`, and what it knows afterwards.
    fn down(&mut self, moment: Moment, at: Duration, reason: usize) -> Result<(), NotTaken> {
        if at < self.heard {
            return Err(NotTaken::Outdated(id(1)));
        }
        self.heard = at;
        self.as_of = self.as_of.max(at);
        self.down = Some((moment, at, reason));
        Ok(())
    }

    fn enable(&mut self, enabled: bool) {
        if self.disabled != enabled {
            // As asked already.
            return;
        }
        self.disabled = !enabled;
        self.last = None;
        self.good = None;
        self.shown = None;
        if enabled {
            self.as_of = self.as_of.max(self.now);
        }
    }

    fn state<'a>(&'a self, reasons: &'a [FieldText]) -> PointState<'a> {
        let last = self.good.as_ref().map(|(value, at)| LastValue {
            value,
            age: Some(self.now - *at),
        });
        match (self.disabled, self.down, self.last) {
            (true, ..) => PointState::Disabled,
            (_, Some((at, _, reason)), _) => PointState::Down {
                reason: &reasons[reason],
                at,
                last,
            },
            (_, _, None) => PointState::NeverRead,
            (_, _, Some((at, _))) if self.now - at >= STALE_AFTER => PointState::Stale { last },
            (_, _, Some((_, false))) => PointState::Bad {
                cause: &BadCause::NotFinite,
                last,
            },
            (_, _, Some((at, true))) => PointState::Ok {
                value: &self.good.as_ref().unwrap().0,
                age: self.now - at,
            },
        }
    }
}

/// What the table was told of the device, kept apart from [`Expected`] and from the table's rules:
/// the newest word, by when it was found and, at one instant, the one told last.
struct Told {
    /// When the word was found, from the start, and the down mark it was, if it was one.
    newest: Option<(Duration, Option<(Moment, usize)>)>,
    disabled: bool,
    /// When the point was enabled last, also from the start. The table's start counts as one.
    enabled_at: (MonotonicTime, Duration),
}

impl Told {
    fn new(table: &Table) -> Self {
        Self {
            newest: None,
            disabled: false,
            enabled_at: (table.now().monotonic(), Duration::ZERO),
        }
    }

    /// When the newest word was found. Nothing came before the table's start.
    fn heard(&self) -> Duration {
        self.newest.map_or(Duration::ZERO, |(at, _)| at)
    }

    /// Whether a down mark found at `at` is to be taken: nothing newer was heard of the device. The
    /// enabling does not count.
    fn takes_down(&self, at: Duration) -> bool {
        at >= self.heard()
    }

    /// Whether a sample that arrived at `at` is to be taken: the point is enabled, and the sample is
    /// newer than the newest word of the device and than the enabling.
    fn takes_sample(&self, at: Duration) -> bool {
        !self.disabled && at >= self.heard() && at >= self.enabled_at.1
    }

    /// The device answered at `at`, whatever became of the value.
    fn answer(&mut self, at: Duration) {
        self.word(at, None);
    }

    /// The table took a down mark found at `at`.
    fn down(&mut self, moment: Moment, at: Duration, reason: usize) {
        self.word(at, Some((moment, reason)));
    }

    fn word(&mut self, at: Duration, down: Option<(Moment, usize)>) {
        if self.newest.is_none_or(|(newest, _)| at >= newest) {
            self.newest = Some((at, down));
        }
    }

    /// The mark that an enabled point must show: the newest word, when that is a down mark.
    fn shown_down<'a>(&self, reasons: &'a [FieldText]) -> Option<(Moment, &'a FieldText)> {
        let (_, down) = self.newest?;
        down.map(|(moment, reason)| (moment, &reasons[reason]))
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever happens in whatever order, a point shows what its history says, and no value is ok
    /// that is not the newest, good and fresh. A down mark is taken exactly when nothing newer was
    /// heard of the device, whenever the point was enabled, and a sample only when it is newer than
    /// that and than the enabling. An enabled point is down exactly when the newest word of its
    /// device is a down mark, however often it was disabled and enabled on the way, and it never
    /// shows a sample from before it was enabled.
    #[test]
    fn a_point_shows_the_newest_that_is_known_of_it(events in vec(event(), 1..80)) {
        let table = Table::with_temperature();
        let reasons = REASONS.map(FieldText::new);
        let mut expected = Expected::default();
        let mut told = Told::new(&table);
        let mut moments = vec![(table.now(), Duration::ZERO)];
        // The last of the moments from before the point was enabled last.
        let mut before_enabling: usize = 0;
        for event in events {
            let moment = |when| match when {
                When::Ago(ago) => moments[moments.len().saturating_sub(ago + 1)],
                When::BeforeEnabling(ago) => moments[before_enabling.saturating_sub(ago)],
            };
            match event {
                Event::Sample { number, when } => {
                    let (arrived, at) = moment(when);
                    let mut observation = table.number(number);
                    observation.arrived = arrived;
                    let answer = expected.sample(number, at);
                    let taken = table.intake.take(id(1), observation);
                    prop_assert_eq!(taken, answer);
                    prop_assert_eq!(taken.is_ok(), told.takes_sample(at), "{:?}", event);
                    told.answer(at);
                }
                Event::Down { when, reason } => {
                    let (moment, at) = moment(when);
                    let answer = expected.down(moment, at, reason);
                    let given = table.intake.mark_down(id(1), reasons[reason].clone(), moment);
                    prop_assert_eq!(given, answer);
                    prop_assert_eq!(given.is_ok(), told.takes_down(at), "{:?}", event);
                    if given.is_ok() {
                        told.down(moment, at, reason);
                    }
                }
                Event::Enable(enabled) => {
                    table.intake.set_enabled(id(1), enabled).unwrap();
                    expected.enable(enabled);
                    if told.disabled == enabled {
                        told.disabled = !enabled;
                        if enabled {
                            told.enabled_at = (table.now().monotonic(), expected.now);
                            let before = moments.iter().rposition(|&(_, at)| at < expected.now);
                            before_enabling = before.unwrap_or(0);
                        }
                    }
                }
                Event::Pass(time) => {
                    table.clock.advance(time);
                    expected.now += time;
                    moments.push((table.now(), expected.now));
                }
                Event::SetCivil(seconds) => {
                    table.clock.set_civil(UNIX_EPOCH + Duration::from_secs(seconds.into()));
                    moments.push((table.now(), expected.now));
                }
            }
            let reading = table.read();
            prop_assert_eq!(reading.state(), expected.state(&reasons), "after {:?}", event);
            let sequence = reading.arrival().map(|arrival| arrival.stamp.sequence);
            prop_assert_eq!(sequence, expected.shown);

            // The same, without the model.
            let down = match reading.state() {
                PointState::Down { reason, at, .. } => Some((at, reason)),
                PointState::Disabled => {
                    prop_assert!(told.disabled, "after {:?}", event);
                    continue;
                }
                _ => None,
            };
            prop_assert!(!told.disabled, "after {:?}", event);
            prop_assert_eq!(down, told.shown_down(&reasons), "after {:?}", event);
            if let Some(arrival) = reading.arrival() {
                prop_assert!(arrival.received >= told.enabled_at.0, "after {:?}", event);
            }
        }
    }
}
