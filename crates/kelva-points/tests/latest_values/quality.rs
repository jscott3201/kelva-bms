//! How a point enters and leaves every quality, and what its age does.

use std::time::{Duration, UNIX_EPOCH};

use kelva_points::sample::{BadCause, DeviceFlags, Observation, Value, Via};
use kelva_points::table::{NotTaken, PointState, Quality};
use kelva_points::text::FieldText;
use proptest::collection::vec;
use proptest::prelude::*;

use crate::support::{BOOT, SECOND, STALE_AFTER, TEMPERATURE, Table, id, number, point, start};

const HOUR: Duration = Duration::from_secs(3600);

#[test]
fn a_point_is_never_read_until_its_first_sample_however_long_that_takes() {
    let table = Table::with_temperature();
    assert_eq!(table.read().state(), PointState::NeverRead);
    table.clock.advance(STALE_AFTER * 100);
    let reading = table.read();
    assert_eq!(reading.state(), PointState::NeverRead);
    assert_eq!(reading.age(), None);
    assert_eq!(reading.arrival(), None);

    table.take(number(13.0));
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn a_value_is_ok_until_stale_after_passes_and_stale_from_that_instant() {
    let table = Table::with_temperature();
    table.take(number(13.0));
    assert_eq!(
        table.read().state(),
        PointState::Ok {
            value: &Value::Number(13.0),
            age: Duration::ZERO,
        }
    );

    let last_fresh = STALE_AFTER - Duration::from_nanos(1);
    table.clock.advance(last_fresh);
    assert_eq!(
        table.read().state(),
        PointState::Ok {
            value: &Value::Number(13.0),
            age: last_fresh,
        }
    );

    table.clock.advance(Duration::from_nanos(1));
    let reading = table.read();
    assert_eq!(
        reading.state(),
        PointState::Stale {
            last: Some(&Value::Number(13.0)),
        }
    );
    assert_eq!(reading.quality(), Quality::Stale);
    assert_eq!(reading.age(), Some(STALE_AFTER));
}

#[test]
fn a_stale_point_is_ok_again_with_the_next_sample() {
    let table = Table::with_temperature();
    table.take(number(13.0));
    table.clock.advance(HOUR);
    assert_eq!(table.quality(), Quality::Stale);

    table.take(number(14.0));
    assert_eq!(
        table.read().state(),
        PointState::Ok {
            value: &Value::Number(14.0),
            age: Duration::ZERO,
        }
    );
}

#[test]
fn a_refused_value_makes_a_point_bad_and_the_next_good_one_ends_it() {
    let table = Table::with_temperature();
    table.take(number(13.0));
    table.take(number(f64::NAN));
    let reading = table.read();
    assert_eq!(reading.state(), PointState::Bad(&BadCause::NotFinite));
    assert_eq!(reading.quality(), Quality::Bad);

    table.take(number(14.0));
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn a_bad_sample_goes_stale_and_shows_no_value_then_either() {
    let table = Table::with_temperature();
    table.take(number(13.0));
    table.take(number(f64::NAN));
    table.clock.advance(STALE_AFTER);
    assert_eq!(table.read().state(), PointState::Stale { last: None });

    table
        .intake
        .mark_down(id(1), FieldText::new("no answer"))
        .unwrap();
    assert!(matches!(
        table.read().state(),
        PointState::Down { last: None, .. }
    ));
}

#[test]
fn a_point_marked_down_keeps_its_last_value_beside_the_reason_until_a_sample_comes() {
    let table = Table::with_temperature();
    let reason = FieldText::new("no answer to 3 requests");
    table.take(number(13.0));
    table.clock.advance(SECOND);
    table.intake.mark_down(id(1), reason.clone()).unwrap();
    for _ in 0..3 {
        let reading = table.read();
        assert_eq!(
            reading.state(),
            PointState::Down {
                reason: &reason,
                last: Some(&Value::Number(13.0)),
            }
        );
        assert_eq!(reading.quality(), Quality::Down);
        // Time alone neither ends it nor turns it to stale.
        table.clock.advance(HOUR);
    }
    assert_eq!(table.read().age(), Some(SECOND + HOUR * 3));

    table.take(number(14.0));
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn a_device_that_comes_back_with_a_refused_value_is_bad_and_not_down() {
    let table = Table::with_temperature();
    table
        .intake
        .mark_down(id(1), FieldText::new("no answer"))
        .unwrap();
    table.take(number(f64::INFINITY));
    assert_eq!(table.quality(), Quality::Bad);
}

#[test]
fn a_point_that_was_never_read_can_be_down_and_has_no_value_then() {
    let table = Table::with_temperature();
    let reason = FieldText::new("no route to the device");
    table.intake.mark_down(id(1), reason.clone()).unwrap();
    let reading = table.read();
    assert_eq!(
        reading.state(),
        PointState::Down {
            reason: &reason,
            last: None,
        }
    );
    assert_eq!(reading.arrival(), None);
}

#[test]
fn a_disabled_point_holds_no_sample_and_takes_nothing_in() {
    let table = Table::with_temperature();
    table.take(number(13.0));
    table.intake.set_enabled(id(1), false).unwrap();

    let refused = Err(NotTaken::Disabled(id(1)));
    assert_eq!(table.intake.take(id(1), number(14.0)), refused);
    let down = table.intake.mark_down(id(1), FieldText::new("no answer"));
    assert_eq!(down, refused);

    let reading = table.read();
    assert_eq!(reading.state(), PointState::Disabled);
    assert_eq!(reading.quality(), Quality::Disabled);
    assert_eq!(reading.arrival(), None);
    assert!(!reading.point().enabled);
}

#[test]
fn a_point_enabled_again_is_never_read_until_a_new_sample_comes() {
    let table = Table::with_temperature();
    table.take(number(13.0));
    table.intake.set_enabled(id(1), false).unwrap();
    table.intake.set_enabled(id(1), true).unwrap();
    assert_eq!(table.read().state(), PointState::NeverRead);
    assert!(table.read().point().enabled);

    table.take(number(14.0));
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn enabling_an_enabled_point_keeps_its_sample_and_its_down_mark() {
    let table = Table::with_temperature();
    table.take(number(13.0));
    table.intake.set_enabled(id(1), true).unwrap();
    assert_eq!(table.quality(), Quality::Ok);

    table
        .intake
        .mark_down(id(1), FieldText::new("no answer"))
        .unwrap();
    table.intake.set_enabled(id(1), true).unwrap();
    assert_eq!(table.quality(), Quality::Down);
}

#[test]
fn a_point_that_starts_disabled_is_disabled_and_not_never_read() {
    let mut disabled = point(1, TEMPERATURE);
    disabled.enabled = false;
    let table = Table::new([disabled]);
    assert_eq!(table.quality(), Quality::Disabled);
}

#[test]
fn what_the_device_says_of_a_value_is_kept_beside_the_quality_and_does_not_change_it() {
    let table = Table::with_temperature();
    let flags = DeviceFlags {
        in_alarm: true,
        fault: true,
        overridden: true,
        out_of_service: true,
    };
    for flags in [None, Some(DeviceFlags::default()), Some(flags)] {
        table.take(Observation {
            flags,
            ..number(13.0)
        });
        let reading = table.read();
        assert_eq!(reading.quality(), Quality::Ok);
        assert_eq!(reading.arrival().unwrap().flags, flags);
    }
    // They stay beside a value that is refused, too.
    table.take(Observation {
        flags: Some(flags),
        ..number(f64::NAN)
    });
    let reading = table.read();
    assert_eq!(reading.quality(), Quality::Bad);
    assert_eq!(reading.arrival().unwrap().flags, Some(flags));
}

#[test]
fn a_sample_says_how_it_came() {
    let table = Table::with_temperature();
    for via in [Via::FirstRead, Via::Notification, Via::Poll, Via::CheckRead] {
        table.take(Observation {
            via,
            ..number(13.0)
        });
        assert_eq!(table.read().arrival().unwrap().via, via);
    }
}

#[test]
fn a_step_of_the_civil_clock_changes_no_age_and_no_quality() {
    let table = Table::with_temperature();
    table.take(number(13.0));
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
fn samples_at_one_civil_time_are_kept_apart_by_one_counter_for_all_points() {
    let table = Table::new([point(1, TEMPERATURE), point(2, TEMPERATURE)]);
    let mut stamps = Vec::new();
    for number_of_point in [1, 2, 2, 1] {
        let id = id(number_of_point);
        table.intake.take(id, number(13.0)).unwrap();
        let reading = table.latest.read(id).unwrap();
        stamps.push(reading.arrival().unwrap().stamp);
        // The clock is set back between samples, and the counter does not follow it.
        table.clock.set_civil(start());
    }
    let sequences: Vec<_> = stamps.iter().map(|stamp| stamp.sequence).collect();
    assert_eq!(sequences, [1, 2, 3, 4]);
    for stamp in stamps {
        assert_eq!((stamp.time, stamp.boot), (start(), BOOT));
    }
}

#[test]
fn only_a_sample_uses_up_a_sequence_number() {
    let mut disabled = point(2, TEMPERATURE);
    disabled.enabled = false;
    let table = Table::new([point(1, TEMPERATURE), disabled]);
    table.take(number(13.0));

    table.intake.take(id(2), number(13.0)).unwrap_err();
    table.intake.take(id(3), number(13.0)).unwrap_err();
    table
        .intake
        .mark_down(id(1), FieldText::new("no answer"))
        .unwrap();
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 1);

    // A refused value is a sample: something came in.
    table.take(number(f64::NAN));
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 2);
}

/// One thing that happens to a point or to its clocks.
#[derive(Clone, Copy, Debug)]
enum Event {
    Good(f64),
    Refused,
    Down,
    Disable,
    Enable,
    Pass(Duration),
    SetCivil(u64),
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        3 => (-40.0..80.0).prop_map(Event::Good),
        1 => Just(Event::Refused),
        1 => Just(Event::Down),
        1 => Just(Event::Disable),
        2 => Just(Event::Enable),
        3 => (0..2 * STALE_AFTER.as_secs()).prop_map(|seconds| Event::Pass(SECOND * seconds as u32)),
        1 => any::<u32>().prop_map(|seconds| Event::SetCivil(seconds.into())),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// A value reads as ok exactly when it is the last thing that came in, nothing was said against
    /// the point since, and less than stale-after has passed.
    #[test]
    fn only_the_last_good_value_is_ok_and_only_while_it_is_fresh(events in vec(event(), 1..60)) {
        let table = Table::with_temperature();
        let mut usable: Option<(f64, Duration)> = None;
        for event in events {
            match event {
                Event::Good(value) => {
                    if table.intake.take(id(1), number(value)).is_ok() {
                        usable = Some((value, Duration::ZERO));
                    }
                }
                Event::Refused => {
                    let _ = table.intake.take(id(1), number(f64::NAN));
                    usable = None;
                }
                Event::Down => {
                    let _ = table.intake.mark_down(id(1), FieldText::new("no answer"));
                    usable = None;
                }
                Event::Disable => {
                    table.intake.set_enabled(id(1), false).unwrap();
                    usable = None;
                }
                Event::Enable => table.intake.set_enabled(id(1), true).unwrap(),
                Event::Pass(time) => {
                    table.clock.advance(time);
                    usable = usable
                        .map(|(value, age)| (value, age + time))
                        .filter(|(_, age)| *age < STALE_AFTER);
                }
                Event::SetCivil(seconds) => {
                    table.clock.set_civil(UNIX_EPOCH + Duration::from_secs(seconds));
                }
            }
            let reading = table.read();
            match (reading.state(), usable) {
                (PointState::Ok { value, age }, Some((expected, expected_age))) => {
                    prop_assert_eq!(value, &Value::Number(expected));
                    prop_assert_eq!(age, expected_age);
                }
                (PointState::Ok { .. }, None) | (_, Some(_)) => {
                    prop_assert!(false, "{:?} after {:?}", reading, event);
                }
                (_, None) => prop_assert_ne!(reading.quality(), Quality::Ok),
            }
        }
    }
}
