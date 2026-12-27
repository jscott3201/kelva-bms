//! A point that is disabled and enabled again while its device is lost or replaced: it reads down,
//! with the driver's reason and time, until an answer of the device ends that.

use std::time::Duration;

use kelva_base::clock::{Moment, SimulatedClock};
use kelva_points::sample::Value;
use kelva_points::table::{Intake, NotTaken, PointState, Quality};
use kelva_points::text::FieldText;

use crate::support::{SECOND, STALE_AFTER, START, TEMPERATURE, Table, id, point, start};

/// What the driver says when the device left its requests unanswered.
const LOST: &str = "the device did not answer 3 requests in a row";

/// What the driver says when another device answers at the device's address.
const REPLACED: &str = "another device was found at the device's address";

fn disable(table: &Table) {
    table.intake.set_enabled(id(1), false).unwrap();
}

fn enable(table: &Table) {
    table.intake.set_enabled(id(1), true).unwrap();
}

/// Point 1 is down for `reason`, as the driver found at `at`, with no value beside it.
fn is_down(table: &Table, reason: &str, at: Moment) {
    let reading = table.read();
    let expected = PointState::Down {
        reason: &FieldText::new(reason),
        at,
        last: None,
    };
    assert_eq!(reading.state(), expected);
    assert_eq!(reading.arrival(), None);
}

/// Marks point 1 down for `reason` now, and gives when that was.
fn lose(table: &Table, reason: &str) -> Moment {
    let at = table.now();
    table.mark_down(reason);
    at
}

#[test]
fn a_point_disabled_before_its_device_is_lost_reads_down_with_the_reason_and_time_once_enabled() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    disable(&table);
    table.clock.advance(SECOND);
    let lost = lose(&table, LOST);
    assert_eq!(table.read().state(), PointState::Disabled);
    assert_eq!(table.read().arrival(), None);

    table.clock.advance(SECOND);
    enable(&table);
    is_down(&table, LOST, lost);
}

#[test]
fn a_point_disabled_after_its_device_is_lost_reads_down_once_enabled() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.clock.advance(SECOND);
    let lost = lose(&table, LOST);
    table.clock.advance(SECOND);
    disable(&table);
    assert_eq!(table.quality(), Quality::Disabled);

    table.clock.advance(SECOND);
    enable(&table);
    // The value from before the disabling is gone, and not shown beside the mark.
    is_down(&table, LOST, lost);
}

#[test]
fn a_down_mark_found_before_the_disable_and_told_after_it_shows_once_enabled() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    table.clock.advance(SECOND);
    // The driver finds the loss here, and its mark waits on the way.
    let lost = table.now();
    table.clock.advance(SECOND);
    disable(&table);
    let mark = table.intake.mark_down(id(1), FieldText::new(LOST), lost);
    assert_eq!(mark, Ok(()));
    enable(&table);
    is_down(&table, LOST, lost);
}

#[test]
fn a_point_that_starts_disabled_reads_down_once_enabled_when_its_device_was_lost_meanwhile() {
    let mut disabled = point(1, TEMPERATURE);
    disabled.enabled = false;
    let table = Table::new([disabled]);
    table.clock.advance(SECOND);
    let lost = lose(&table, LOST);
    enable(&table);
    is_down(&table, LOST, lost);
}

#[test]
fn a_point_enabled_under_a_lost_device_is_ok_with_the_new_sample_alone_once_the_device_answers() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    lose(&table, LOST);
    disable(&table);
    enable(&table);

    table.clock.advance(SECOND);
    table.take_number(14.0);
    let reading = table.read();
    let expected = PointState::Ok {
        value: &Value::Number(14.0),
        age: Duration::ZERO,
    };
    assert_eq!(reading.state(), expected);
    assert_eq!(reading.arrival().unwrap().stamp.sequence, 2);
    // A bad answer after it has the new value beside it, and not the one from before the disabling.
    table.take_number(f64::NAN);
    let reading = table.read();
    let PointState::Bad { last, .. } = reading.state() else {
        panic!("{reading:?}");
    };
    assert_eq!(last.unwrap().value, &Value::Number(14.0));
}

#[test]
fn a_down_mark_ended_by_an_answer_before_the_disable_does_not_come_back() {
    let table = Table::with_temperature();
    lose(&table, LOST);
    table.take_number(13.0);
    disable(&table);
    enable(&table);
    assert_eq!(table.read().state(), PointState::NeverRead);
}

#[test]
fn a_down_mark_from_before_a_disable_never_comes_back_once_the_device_answered_while_disabled() {
    let table = Table::with_temperature();
    lose(&table, LOST);
    disable(&table);
    table.clock.advance(SECOND);
    // The driver still reads the point, and the table keeps no value of a disabled point.
    let answered = table.number(13.0);
    let refused = Err(NotTaken::Disabled(id(1)));
    assert_eq!(table.intake.take(id(1), answered), refused);
    assert_eq!(table.quality(), Quality::Disabled);

    table.clock.advance(SECOND);
    enable(&table);
    assert_eq!(table.read().state(), PointState::NeverRead);
    assert_eq!(table.read().arrival(), None);
}

#[test]
fn an_answer_at_the_instant_of_the_down_mark_ends_it_on_a_disabled_point() {
    let table = Table::with_temperature();
    lose(&table, LOST);
    disable(&table);
    let refused = Err(NotTaken::Disabled(id(1)));
    assert_eq!(table.intake.take(id(1), table.number(13.0)), refused);
    enable(&table);
    assert_eq!(table.read().state(), PointState::NeverRead);
}

#[test]
fn an_answer_from_before_the_enabling_that_comes_after_it_ends_the_down_mark_and_is_not_taken_in() {
    let table = Table::with_temperature();
    let lost = lose(&table, LOST);
    disable(&table);
    table.clock.advance(SECOND);
    let answered = table.number(13.0);
    table.clock.advance(SECOND);
    enable(&table);
    is_down(&table, LOST, lost);

    let refused = Err(NotTaken::Outdated(id(1)));
    assert_eq!(table.intake.take(id(1), answered), refused);
    assert_eq!(table.read().state(), PointState::NeverRead);
    assert_eq!(table.read().arrival(), None);
    // The first answer after the enabling is the first sample that the point holds.
    table.take_number(14.0);
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 1);
}

#[test]
fn a_down_mark_older_than_an_answer_given_while_disabled_is_refused_afterwards() {
    let table = Table::with_temperature();
    lose(&table, LOST);
    disable(&table);
    table.clock.advance(SECOND);
    // The driver found the device replaced here, and its mark waits on the way.
    let replaced = table.now();
    table.clock.advance(SECOND);
    table.intake.take(id(1), table.number(13.0)).unwrap_err();

    let late = table
        .intake
        .mark_down(id(1), FieldText::new(REPLACED), replaced);
    assert_eq!(late, Err(NotTaken::Outdated(id(1))));
    enable(&table);
    assert_eq!(table.read().state(), PointState::NeverRead);
}

#[test]
fn an_answer_from_before_the_down_mark_leaves_it_whether_the_point_is_enabled_or_not() {
    let table = Table::with_temperature();
    let old = table.number(13.0);
    table.clock.advance(SECOND);
    let lost = lose(&table, LOST);
    let outdated = Err(NotTaken::Outdated(id(1)));
    assert_eq!(table.intake.take(id(1), old.clone()), outdated);
    is_down(&table, LOST, lost);

    disable(&table);
    let disabled = Err(NotTaken::Disabled(id(1)));
    assert_eq!(table.intake.take(id(1), old.clone()), disabled);
    table.clock.advance(SECOND);
    enable(&table);
    assert_eq!(table.intake.take(id(1), old), outdated);
    is_down(&table, LOST, lost);
}

#[test]
fn a_time_that_has_not_come_yet_ends_no_down_mark_and_is_refused_on_a_disabled_point_too() {
    let table = Table::with_temperature();
    let before = table.now();
    table.clock.advance(SECOND);
    let lost = lose(&table, LOST);
    disable(&table);
    // A clock that began with the table's and runs ahead of it.
    let ahead = SimulatedClock::starting_at(start());
    ahead.advance(2 * SECOND);
    let ahead = ahead.clock().now();

    let mark = |at| table.intake.mark_down(id(1), FieldText::new(REPLACED), at);
    assert_eq!(mark(before), Err(NotTaken::Outdated(id(1))));
    assert_eq!(mark(ahead), Err(NotTaken::AfterNow(id(1))));
    let mut early = table.number(13.0);
    early.arrived = ahead;
    let disabled = Err(NotTaken::Disabled(id(1)));
    assert_eq!(table.intake.take(id(1), early.clone()), disabled);

    enable(&table);
    is_down(&table, LOST, lost);
    let after_now = Err(NotTaken::AfterNow(id(1)));
    assert_eq!(table.intake.take(id(1), early), after_now);
    is_down(&table, LOST, lost);
}

#[test]
fn a_point_enabled_while_another_device_answers_in_its_place_reads_down_for_that() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    let replaced = lose(&table, REPLACED);
    disable(&table);
    table.clock.advance(SECOND);
    enable(&table);
    is_down(&table, REPLACED, replaced);
}

#[test]
fn the_newest_reason_shows_when_the_device_was_replaced_while_the_point_was_disabled() {
    let table = Table::with_temperature();
    lose(&table, LOST);
    disable(&table);
    table.clock.advance(SECOND);
    let replaced = lose(&table, REPLACED);
    // The same silence, said again at the same time: the newest words count.
    table
        .intake
        .mark_down(id(1), FieldText::new(REPLACED), replaced)
        .unwrap();
    assert_eq!(table.quality(), Quality::Disabled);
    enable(&table);
    is_down(&table, REPLACED, replaced);
}

#[test]
fn a_down_mark_stays_through_many_disables_and_enables_and_shows_only_while_enabled() {
    let table = Table::with_temperature();
    let lost = lose(&table, LOST);
    for _ in 0..5 {
        table.clock.advance(SECOND);
        disable(&table);
        assert_eq!(table.read().state(), PointState::Disabled);
        // Asked twice, it stays as it is.
        disable(&table);
        table.clock.advance(SECOND);
        enable(&table);
        enable(&table);
        is_down(&table, LOST, lost);
    }
}

#[test]
fn a_point_enabled_under_a_lost_device_never_turns_stale_or_ok_by_itself() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    let lost = lose(&table, LOST);
    disable(&table);
    enable(&table);
    for _ in 0..3 {
        table.clock.advance(STALE_AFTER * 100);
        is_down(&table, LOST, lost);
    }
}

#[test]
fn a_down_mark_found_before_the_table_was_made_is_refused_whether_the_point_starts_enabled_or_disabled()
 {
    let clock = SimulatedClock::starting_at(start());
    clock.advance(SECOND);
    // The driver found the loss before the table was made, and the mark comes after.
    let found = clock.clock().now();
    clock.advance(SECOND);
    let mut disabled = point(2, TEMPERATURE);
    disabled.enabled = false;
    let points = [point(1, TEMPERATURE), disabled];
    let intake = Intake::new(points, clock.clock(), START + 1).unwrap();
    for number in [1, 2] {
        let mark = intake.mark_down(id(number), FieldText::new(LOST), found);
        assert_eq!(mark, Err(NotTaken::Outdated(id(number))));
    }

    let latest = intake.latest_values();
    assert_eq!(latest.read(id(2)).unwrap().state(), PointState::Disabled);
    intake.set_enabled(id(2), true).unwrap();
    for number in [1, 2] {
        let reading = latest.read(id(number)).unwrap();
        assert_eq!(reading.state(), PointState::NeverRead);
    }
}

/// The point is disabled, its device is found lost at T2, the point is enabled at T3, and the mark
/// reaches the table only after that. Gives T2, and the mark as the driver tells it.
fn found_before_the_enabling(table: &Table) -> (Moment, impl Fn() -> Result<(), NotTaken>) {
    disable(table);
    table.clock.advance(SECOND);
    let found = table.now();
    table.clock.advance(SECOND);
    let late = move || table.intake.mark_down(id(1), FieldText::new(LOST), found);
    (found, late)
}

#[test]
fn a_late_down_mark_found_before_the_enabling_reads_down_with_its_reason_and_time() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    let (found, late) = found_before_the_enabling(&table);
    enable(&table);
    assert_eq!(table.read().state(), PointState::NeverRead);

    table.clock.advance(SECOND);
    assert_eq!(late(), Ok(()));
    is_down(&table, LOST, found);
}

#[test]
fn a_late_down_mark_is_refused_once_the_device_answered_after_it_while_the_point_was_disabled() {
    let table = Table::with_temperature();
    let (found, late) = found_before_the_enabling(&table);
    let answered = table.number(13.0);
    assert!(found.monotonic() < answered.arrived.monotonic());
    let refused = Err(NotTaken::Disabled(id(1)));
    assert_eq!(table.intake.take(id(1), answered), refused);

    table.clock.advance(SECOND);
    enable(&table);
    table.clock.advance(SECOND);
    assert_eq!(late(), Err(NotTaken::Outdated(id(1))));
    assert_eq!(table.read().state(), PointState::NeverRead);
}

#[test]
fn a_late_down_mark_is_refused_once_an_answer_after_it_was_refused_as_from_before_the_enabling() {
    let table = Table::with_temperature();
    let (_found, late) = found_before_the_enabling(&table);
    // The device answered after it found the loss, and before the point was enabled.
    let answered = table.number(13.0);
    table.clock.advance(SECOND);
    enable(&table);
    table.clock.advance(SECOND);
    assert_eq!(
        table.intake.take(id(1), answered),
        Err(NotTaken::Outdated(id(1)))
    );

    assert_eq!(late(), Err(NotTaken::Outdated(id(1))));
    assert_eq!(table.read().state(), PointState::NeverRead);
    assert_eq!(table.read().arrival(), None);
}

#[test]
fn a_late_down_mark_from_before_the_enabling_lets_no_sample_from_before_the_enabling_in() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    let (found, late) = found_before_the_enabling(&table);
    // The device answered after it found the loss, and the answer waits on the way.
    let answered = table.number(14.0);
    assert!(found.monotonic() < answered.arrived.monotonic());
    table.clock.advance(SECOND);
    enable(&table);
    table.clock.advance(SECOND);
    assert_eq!(late(), Ok(()));
    is_down(&table, LOST, found);

    // The mark is older than the enabling, and opens no way in for what was read before it.
    let refused = Err(NotTaken::Outdated(id(1)));
    assert_eq!(table.intake.take(id(1), answered), refused);
    let reading = table.read();
    assert_ne!(reading.quality(), Quality::Ok);
    assert_eq!(reading.arrival(), None);
    // The device answered after the mark, which ends it, and nothing since the enabling is known.
    assert_eq!(reading.state(), PointState::NeverRead);
    assert_eq!(late(), Err(NotTaken::Outdated(id(1))));
}

#[test]
fn a_late_down_mark_followed_by_a_sample_read_after_the_enabling_is_ok_with_that_sample_alone() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    let (found, late) = found_before_the_enabling(&table);
    enable(&table);
    table.clock.advance(SECOND);
    late().unwrap();
    is_down(&table, LOST, found);

    table.clock.advance(SECOND);
    table.take_number(14.0);
    let reading = table.read();
    let expected = PointState::Ok {
        value: &Value::Number(14.0),
        age: Duration::ZERO,
    };
    assert_eq!(reading.state(), expected);
    assert_eq!(reading.arrival().unwrap().stamp.sequence, 2);
    // The mark is older than that answer, and cannot come back.
    assert_eq!(late(), Err(NotTaken::Outdated(id(1))));
}

#[test]
fn a_late_down_mark_older_than_the_one_kept_is_refused_and_the_kept_one_stays() {
    let table = Table::with_temperature();
    let older = table.now();
    table.clock.advance(SECOND);
    let kept = lose(&table, REPLACED);
    disable(&table);
    table.clock.advance(SECOND);
    enable(&table);
    let late = table.intake.mark_down(id(1), FieldText::new(LOST), older);
    assert_eq!(late, Err(NotTaken::Outdated(id(1))));
    is_down(&table, REPLACED, kept);
}
