//! When a value arrived, what is refused as too old or too early, and the order of samples.

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::{Moment, SimulatedClock};
use kelva_points::sample::{BadCause, Value};
use kelva_points::table::{Intake, LastValue, NotTaken, PointState, Quality};
use kelva_points::text::FieldText;
use proptest::collection::vec;
use proptest::prelude::*;

use crate::support::{BOOT, SECOND, STALE_AFTER, TEMPERATURE, Table, id, point, polled, start};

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

    for old in [queued, while_disabled] {
        refuses(&table, old.arrived, NotTaken::Outdated(id(1)));
        assert_eq!(table.read().state(), PointState::NeverRead);
    }
    table.take_number(14.0);
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 1);
}

#[test]
fn a_sample_from_before_the_table_was_made_is_refused() {
    let clock = SimulatedClock::starting_at(start());
    let before = clock.clock().now();
    clock.advance(SECOND);
    let intake = Intake::new([point(1, TEMPERATURE)], clock.clock(), BOOT).unwrap();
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
        assert_eq!((stamp.time, stamp.boot), (start(), BOOT));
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

/// One thing that happens to a point or to its clocks. `ago` picks one of the moments there have
/// been, counted back from the newest.
#[derive(Clone, Copy, Debug)]
enum Event {
    Sample { number: f64, ago: usize },
    Down { ago: usize },
    Enable(bool),
    Pass(Duration),
    SetCivil(u32),
}

fn event() -> impl Strategy<Value = Event> {
    // Mostly now, and at times from before.
    let ago = || prop_oneof![3 => Just(0), 2 => 0..4_usize];
    let number = prop_oneof![3 => -40.0..80.0, 1 => Just(f64::NAN)];
    prop_oneof![
        4 => (number, ago()).prop_map(|(number, ago)| Event::Sample { number, ago }),
        1 => ago().prop_map(|ago| Event::Down { ago }),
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
    as_of: Duration,
    down: Option<Moment>,
    /// When the last sample arrived, and whether it was good.
    last: Option<(Duration, bool)>,
    good: Option<(Value, Duration)>,
    sequence: u64,
    /// The sequence number of the last sample.
    shown: Option<u64>,
}

impl Expected {
    fn answer(&self, at: Duration) -> Result<(), NotTaken> {
        if self.disabled {
            Err(NotTaken::Disabled(id(1)))
        } else if at < self.as_of {
            Err(NotTaken::Outdated(id(1)))
        } else {
            Ok(())
        }
    }

    fn state<'a>(&'a self, reason: &'a FieldText) -> PointState<'a> {
        let last = self.good.as_ref().map(|(value, at)| LastValue {
            value,
            age: Some(self.now - *at),
        });
        match (self.disabled, self.down, self.last) {
            (true, ..) => PointState::Disabled,
            (_, Some(at), _) => PointState::Down { reason, at, last },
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

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever happens in whatever order, a point shows what its history says, and no value is ok
    /// that is not the newest, good and fresh.
    #[test]
    fn a_point_shows_the_newest_that_is_known_of_it(events in vec(event(), 1..80)) {
        let table = Table::with_temperature();
        let reason = FieldText::new("no answer");
        let mut expected = Expected::default();
        let mut moments = vec![(table.now(), Duration::ZERO)];
        for event in events {
            let moment = |ago: usize| moments[moments.len().saturating_sub(ago + 1)];
            match event {
                Event::Sample { number, ago } => {
                    let (arrived, at) = moment(ago);
                    let mut observation = table.number(number);
                    observation.arrived = arrived;
                    let answer = expected.answer(at);
                    prop_assert_eq!(table.intake.take(id(1), observation), answer);
                    if answer.is_ok() {
                        expected.sequence += 1;
                        expected.shown = Some(expected.sequence);
                        expected.as_of = at;
                        expected.down = None;
                        expected.last = Some((at, number.is_finite()));
                        if number.is_finite() {
                            expected.good = Some((Value::Number(number), at));
                        }
                    }
                }
                Event::Down { ago } => {
                    let (moment, at) = moment(ago);
                    let answer = expected.answer(at);
                    let given = table.intake.mark_down(id(1), reason.clone(), moment);
                    prop_assert_eq!(given, answer);
                    if answer.is_ok() {
                        expected.as_of = at;
                        expected.down = Some(moment);
                    }
                }
                Event::Enable(enabled) => {
                    table.intake.set_enabled(id(1), enabled).unwrap();
                    if expected.disabled == enabled {
                        expected = Expected {
                            now: expected.now,
                            disabled: !enabled,
                            as_of: expected.now,
                            sequence: expected.sequence,
                            ..Expected::default()
                        };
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
            prop_assert_eq!(reading.state(), expected.state(&reason), "after {:?}", event);
            let sequence = reading.arrival().map(|arrival| arrival.stamp.sequence);
            prop_assert_eq!(sequence, expected.shown);
        }
    }
}
