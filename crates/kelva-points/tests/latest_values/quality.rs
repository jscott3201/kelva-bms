//! How a point enters and leaves every quality, and what stands beside it.

use std::time::Duration;

use kelva_points::sample::{BadCause, DeviceFlags, Observation, Value, Via};
use kelva_points::table::{LastValue, NotTaken, PointState, Quality};
use kelva_points::text::FieldText;

use crate::support::{SECOND, STALE_AFTER, TEMPERATURE, Table, id, point};

const HOUR: Duration = Duration::from_secs(3600);

const THIRTEEN: Value = Value::Number(13.0);

/// The last good value 13, at this age.
fn thirteen(age: Duration) -> Option<LastValue<'static>> {
    Some(LastValue {
        value: &THIRTEEN,
        age: Some(age),
    })
}

#[test]
fn a_point_is_never_read_until_its_first_sample_however_long_that_takes() {
    let table = Table::with_temperature();
    assert_eq!(table.read().state(), PointState::NeverRead);
    table.clock.advance(STALE_AFTER * 100);
    let reading = table.read();
    assert_eq!(reading.state(), PointState::NeverRead);
    assert_eq!(reading.sample_age(), None);
    assert_eq!(reading.arrival(), None);

    table.take_number(13.0);
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn a_value_is_ok_until_stale_after_passes_and_stale_from_that_instant() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    assert_eq!(
        table.read().state(),
        PointState::Ok {
            value: &THIRTEEN,
            age: Duration::ZERO,
        }
    );

    let last_fresh = STALE_AFTER - Duration::from_nanos(1);
    table.clock.advance(last_fresh);
    assert_eq!(
        table.read().state(),
        PointState::Ok {
            value: &THIRTEEN,
            age: last_fresh,
        }
    );

    table.clock.advance(Duration::from_nanos(1));
    let reading = table.read();
    assert_eq!(
        reading.state(),
        PointState::Stale {
            last: thirteen(STALE_AFTER),
        }
    );
    assert_eq!(reading.quality(), Quality::Stale);
    assert_eq!(reading.sample_age(), Some(STALE_AFTER));
}

#[test]
fn a_stale_point_is_ok_again_with_the_next_sample() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.clock.advance(HOUR);
    assert_eq!(table.quality(), Quality::Stale);

    table.take_number(14.0);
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
    table.take_number(f64::NAN);
    let reading = table.read();
    assert_eq!(
        reading.state(),
        PointState::Bad {
            cause: &BadCause::NotFinite,
            last: None,
        }
    );
    assert_eq!(reading.quality(), Quality::Bad);

    table.take_number(14.0);
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn the_last_good_value_stays_through_bad_samples_stale_and_down_at_its_own_age() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    // Two bad samples, so that the value is carried from one to the next.
    for age in 1..=2 {
        table.clock.advance(SECOND);
        table.take_number(f64::NAN);
        assert_eq!(
            table.read().state(),
            PointState::Bad {
                cause: &BadCause::NotFinite,
                last: thirteen(SECOND * age),
            }
        );
    }

    // The sample goes stale by its own age, and the value beside it is older than the sample.
    table.clock.advance(STALE_AFTER);
    let reading = table.read();
    let age = SECOND * 2 + STALE_AFTER;
    assert_eq!(
        reading.state(),
        PointState::Stale {
            last: thirteen(age),
        }
    );
    assert_eq!(reading.sample_age(), Some(STALE_AFTER));

    table.mark_down("no answer");
    assert!(matches!(
        table.read().state(),
        PointState::Down { last, .. } if last == thirteen(age)
    ));
}

#[test]
fn a_point_that_never_had_a_good_value_shows_none_when_it_is_stale_or_down() {
    let table = Table::with_temperature();
    table.take_number(f64::NAN);
    table.clock.advance(STALE_AFTER);
    assert_eq!(table.read().state(), PointState::Stale { last: None });
    table.mark_down("no answer");
    assert!(matches!(
        table.read().state(),
        PointState::Down { last: None, .. }
    ));
}

#[test]
fn a_point_marked_down_keeps_its_last_value_beside_the_reason_until_a_sample_comes() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.clock.advance(SECOND);
    let at = table.now();
    table.mark_down("no answer to 3 requests");
    for hours in 0..3 {
        let reading = table.read();
        assert_eq!(
            reading.state(),
            PointState::Down {
                reason: &FieldText::new("no answer to 3 requests"),
                at,
                last: thirteen(SECOND + HOUR * hours),
            }
        );
        assert_eq!(reading.quality(), Quality::Down);
        // Time alone neither ends it nor turns it to stale.
        table.clock.advance(HOUR);
    }

    table.take_number(14.0);
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn a_second_down_mark_replaces_the_reason_and_the_time_and_keeps_the_last_value() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.mark_down("no answer");
    let first = table.now();
    // The same silence, better explained.
    table.mark_down("no route to the device");
    assert_eq!(
        table.read().state(),
        PointState::Down {
            reason: &FieldText::new("no route to the device"),
            at: first,
            last: thirteen(Duration::ZERO),
        }
    );

    table.clock.advance(SECOND);
    table.mark_down("no answer again");
    assert_eq!(
        table.read().state(),
        PointState::Down {
            reason: &FieldText::new("no answer again"),
            at: table.now(),
            last: thirteen(SECOND),
        }
    );
}

#[test]
fn a_device_that_comes_back_with_a_refused_value_is_bad_and_not_down() {
    let table = Table::with_temperature();
    table.mark_down("no answer");
    table.take_number(f64::INFINITY);
    assert_eq!(table.quality(), Quality::Bad);
}

#[test]
fn a_point_that_was_never_read_can_be_down_and_has_no_value_then() {
    let table = Table::with_temperature();
    table.mark_down("no route to the device");
    let reading = table.read();
    assert_eq!(
        reading.state(),
        PointState::Down {
            reason: &FieldText::new("no route to the device"),
            at: table.now(),
            last: None,
        }
    );
    assert_eq!(reading.arrival(), None);
}

#[test]
fn a_disabled_point_holds_no_sample_and_shows_no_down_mark() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.take_number(f64::NAN);
    table.intake.set_enabled(id(1), false).unwrap();

    let refused = Err(NotTaken::Disabled(id(1)));
    assert_eq!(table.intake.take(id(1), table.number(14.0)), refused);
    // It is kept for when the point is enabled again, and the point is disabled meanwhile.
    let down = table
        .intake
        .mark_down(id(1), FieldText::new("no answer"), table.now());
    assert_eq!(down, Ok(()));

    let reading = table.read();
    assert_eq!(reading.state(), PointState::Disabled);
    assert_eq!(reading.quality(), Quality::Disabled);
    assert_eq!(reading.arrival(), None);
    assert!(!reading.point().enabled);
}

#[test]
fn a_point_enabled_again_is_never_read_and_has_lost_its_last_good_value() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.intake.set_enabled(id(1), false).unwrap();
    table.intake.set_enabled(id(1), true).unwrap();
    assert_eq!(table.read().state(), PointState::NeverRead);
    assert!(table.read().point().enabled);

    table.take_number(f64::NAN);
    assert!(matches!(
        table.read().state(),
        PointState::Bad { last: None, .. }
    ));
    table.take_number(14.0);
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn enabling_an_enabled_point_keeps_its_sample_and_its_down_mark() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.intake.set_enabled(id(1), true).unwrap();
    assert_eq!(table.quality(), Quality::Ok);

    table.mark_down("no answer");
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
            ..table.number(13.0)
        });
        let reading = table.read();
        assert_eq!(reading.quality(), Quality::Ok);
        assert_eq!(reading.arrival().unwrap().flags, flags);
    }
    // They stay beside a value that is refused, too.
    table.take(Observation {
        flags: Some(flags),
        ..table.number(f64::NAN)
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
            ..table.number(13.0)
        });
        assert_eq!(table.read().arrival().unwrap().via, via);
    }
}
