//! Points that no device has: who may write them, what becomes of what a service publishes, and what a reader sees when
//! the service has stopped.

use std::time::Duration;
use std::{mem, thread};

use kelva_base::clock::{Moment, SimulatedClock};
use kelva_base::supervision::Fence;
use kelva_points::point::{Accepts, Kind, Point, PointUnit, Scale, Unit};
use kelva_points::sample::{BadCause, Value, Via};
use kelva_points::table::publishing::{
    Declared, LONGEST_AGE, NoHandle, PublishRefused, PublishedPoint, Publisher, PublisherHandle,
    SHORTEST_AGE, Taken,
};
use kelva_points::table::{Intake, InvalidPoint, LastValue, NotTaken, PointState, Quality};
use kelva_points::text::FieldText;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

use crate::support::{SECOND, START, TEMPERATURE, Table, id, point, start};

const SERVICE: Publisher = Publisher::new("device_health");
const OTHER: Publisher = Publisher::new("schedules");

/// The age that is declared for every published point here but those that are about the age.
const AGE: Duration = Duration::from_secs(60);

/// The smallest step of the clock.
const INSTANT: Duration = Duration::from_nanos(1);

const SUPPLY_AIR: Accepts = Accepts::Number {
    unit: Some(PointUnit {
        unit: Unit::DegreesCelsius,
        scale: Scale::Absolute,
    }),
    unit_is_stated: false,
    range: Some(-40.0..=80.0),
};

type Finding = Result<Value, FieldText>;

fn number(number: f64) -> Finding {
    Ok(Value::Number(number))
}

fn no_value(reason: &str) -> Finding {
    Err(FieldText::new(reason))
}

fn published(number: u8, publisher: Publisher, accepts: Accepts) -> PublishedPoint {
    let point = Point {
        stale_after: AGE,
        ..point(number, accepts)
    };
    PublishedPoint { publisher, point }
}

/// A table with the one point 1, which [`SERVICE`] publishes.
pub fn table(accepts: Accepts) -> Table {
    Table::with_published([], [published(1, SERVICE, accepts)])
}

/// What a service says of a point that it knows as it is.
fn declared(point: &Point) -> Declared {
    Declared {
        point: point.id,
        kind: point.kind(),
        unit: point.unit(),
    }
}

/// A run of [`SERVICE`]: what its supervisor keeps, and what it publishes point 1 with.
pub struct Run {
    pub fence: Fence,
    handle: PublisherHandle,
}

impl Run {
    pub fn of(table: &Table) -> Self {
        let fence = Fence::default();
        let point = declared(table.read().point());
        let handle = table
            .intake
            .publisher_handle(SERVICE, [point], fence.pass())
            .unwrap();
        Self { fence, handle }
    }

    pub fn publish(&self, finding: Finding, found: Moment) -> Result<Taken, PublishRefused> {
        self.handle.publish(id(1), finding, found)
    }
}

/// All that a reader sees of every point.
fn shown(table: &Table) -> Vec<String> {
    let readings = table.latest.points().map(|id| table.latest.read(id));
    readings
        .map(|reading| {
            let reading = reading.unwrap();
            format!("{:?} {:?}", reading.state(), reading.arrival())
        })
        .collect()
}

/// Its service gives the unit, so nobody has to state it.
#[test]
fn a_published_number_never_has_the_mark_of_a_stated_unit() {
    let mut accepts = SUPPLY_AIR;
    for is_stated in [false, true] {
        if let Accepts::Number { unit_is_stated, .. } = &mut accepts {
            *unit_is_stated = is_stated;
        }
        let table = table(accepts.clone());
        let run = Run::of(&table);
        for (finding, quality) in [
            (number(13.0), Quality::Ok),
            (no_value("gone"), Quality::Bad),
        ] {
            run.publish(finding, table.now()).unwrap();
            assert_eq!(table.quality(), quality);
            assert!(!table.read().unit_stated_not_read());
        }
    }
}

#[test]
fn a_published_point_is_never_read_until_its_service_publishes_and_again_after_a_start_of_the_node()
{
    let before = table(TEMPERATURE);
    assert_eq!(before.read().state(), PointState::NeverRead);
    let run = Run::of(&before);
    assert_eq!(before.read().state(), PointState::NeverRead);
    assert_eq!(run.publish(number(13.0), before.now()), Ok(Taken::Good));
    assert_eq!(before.quality(), Quality::Ok);
    let arrival = *before.read().arrival().unwrap();
    assert_eq!((arrival.via, arrival.flags), (Via::Published, None));
    assert_eq!(arrival.stamp.time, start());
    assert_eq!((arrival.stamp.start, arrival.stamp.sequence), (START, 1));

    // The machine's clock goes on, and the values are in memory only.
    let point = published(1, SERVICE, TEMPERATURE);
    let intake = Intake::with_published([], [point], before.clock.clock(), START + 1).unwrap();
    let latest = intake.latest_values();
    let after = Table {
        clock: before.clock,
        intake,
        latest,
    };
    assert_eq!(after.read().state(), PointState::NeverRead);
    let run = Run::of(&after);
    after.clock.advance(AGE);
    assert_eq!(after.read().state(), PointState::NeverRead);
    run.publish(number(14.0), after.now()).unwrap();
    assert_eq!(after.quality(), Quality::Ok);
}

#[test]
fn a_finding_that_is_told_late_has_the_age_and_the_time_of_day_of_when_it_was_found() {
    let table = table(TEMPERATURE);
    let run = Run::of(&table);
    let found = table.now();
    table.clock.advance(SECOND);
    run.publish(number(13.0), found).unwrap();
    let reading = table.read();
    let arrival = reading.arrival().unwrap();
    assert_eq!(arrival.stamp.time, found.civil());
    assert_eq!(arrival.received, found.monotonic());
    assert_eq!(reading.sample_age(), Some(SECOND));
}

#[test]
fn a_service_that_publishes_every_third_of_the_age_keeps_its_point_ok_or_bad_with_its_reason() {
    let table = table(TEMPERATURE);
    let run = Run::of(&table);
    let reason = FieldText::new("two sources disagree");
    for round in 0..12 {
        let is_good = round % 4 != 3;
        let finding = if is_good {
            number(13.0)
        } else {
            Err(reason.clone())
        };
        run.publish(finding, table.now()).unwrap();
        // One is late by as much again, and the point still stands.
        table.clock.advance(AGE / 3 * 2);
        match table.read().state() {
            PointState::Ok { value, .. } if is_good => assert_eq!(value, &Value::Number(13.0)),
            PointState::Bad { cause, .. } if !is_good => {
                assert_eq!(cause, &BadCause::PublisherSaysBad(reason.clone()));
            }
            state => panic!("{round}: {state:?}"),
        }
    }
}

/// What can happen to a service after its last finding. Gives back what of the run is still there.
type Happens = fn(&Table, Run) -> Option<Run>;

const WAYS_TO_STOP: [(&str, Happens); 5] = [
    ("it hangs and says nothing", |_, run| Some(run)),
    ("it ended, or is parked", |_, run| {
        run.fence.close();
        None
    }),
    (
        "it crashed, and its supervisor has not looked yet",
        |_, run| {
            mem::forget(run.fence);
            let handle = run.handle;
            let crash = thread::spawn(move || {
                let _handle = handle;
                panic!("a service fails, as this test asks");
            });
            crash.join().unwrap_err();
            None
        },
    ),
    (
        "it was given up, and its thread still runs",
        |table, run| {
            run.fence.close();
            for finding in [number(99.0), no_value("late")] {
                let refused = run.publish(finding, table.now());
                assert_eq!(refused, Err(PublishRefused::PassIsOver));
            }
            Some(run)
        },
    ),
    ("a new run has published nothing yet", |table, run| {
        run.fence.close();
        Some(Run::of(table))
    }),
];

#[test]
fn whatever_stops_a_service_its_last_finding_stands_until_its_age_has_passed_and_is_stale_then() {
    let (told_late, before) = (5 * SECOND, Value::Number(12.0));
    let reason = FieldText::new("no answer from the source");
    for (name, happens) in WAYS_TO_STOP {
        for finding in [number(13.0), Err(reason.clone())] {
            let table = table(TEMPERATURE);
            let run = Run::of(&table);
            run.publish(Ok(before.clone()), table.now()).unwrap();
            table.clock.advance(SECOND);
            let found = table.now();
            table.clock.advance(told_late);
            run.publish(finding.clone(), found).unwrap();

            let _left = happens(&table, run);
            let cause = BadCause::PublisherSaysBad(reason.clone());
            let (good, older) = match &finding {
                Ok(value) => (value, Duration::ZERO),
                Err(_) => (&before, SECOND),
            };
            let stands = |age: Duration| {
                let last = LastValue {
                    value: good,
                    age: Some(age + older),
                };
                let expected = match &finding {
                    Ok(value) => PointState::Ok { value, age },
                    Err(_) => PointState::Bad {
                        cause: &cause,
                        last: Some(last),
                    },
                };
                assert_eq!(table.read().state(), expected, "{name}");
            };
            stands(told_late);
            // The age counts from when it was found, and not from when it was told.
            table.clock.advance(AGE - told_late - INSTANT);
            stands(AGE - INSTANT);
            for step in [INSTANT, 100 * AGE] {
                table.clock.advance(step);
                let reading = table.read();
                let PointState::Stale { last: Some(last) } = reading.state() else {
                    panic!("{name}: {reading:?}");
                };
                assert_eq!(last.value, good, "{name}");
            }
        }
    }
}

#[test]
fn a_service_whose_source_hangs_and_that_repeats_its_old_finding_goes_stale_by_the_age_of_it() {
    for finding in [number(13.0), no_value("no answer")] {
        let table = table(TEMPERATURE);
        let run = Run::of(&table);
        let found = table.now();
        let taken = run.publish(finding.clone(), found).unwrap();
        let quality = table.quality();
        for third in 1..=6 {
            table.clock.advance(AGE / 3);
            // The same time again is taken, and makes nothing younger.
            assert_eq!(run.publish(finding.clone(), found), Ok(taken.clone()));
            let expected = if third < 3 { quality } else { Quality::Stale };
            assert_eq!(table.quality(), expected, "{third}");
        }
        run.publish(number(14.0), table.now()).unwrap();
        assert_eq!(table.quality(), Quality::Ok);
    }
}

#[test]
fn the_value_of_a_new_run_stands_and_the_old_one_puts_none_over_it() {
    let table = table(TEMPERATURE);
    let old = Run::of(&table);
    table.clock.advance(SECOND);
    let earlier = table.now();
    table.clock.advance(SECOND);
    old.publish(number(13.0), table.now()).unwrap();
    old.fence.close();
    let new = Run::of(&table);

    // What the new run found before the last finding of the old one is old, whoever found it.
    let outdated = Err(PublishRefused::Outdated(id(1)));
    assert_eq!(new.publish(number(14.0), earlier), outdated);
    assert_eq!(new.publish(number(14.0), table.now()), Ok(Taken::Good));
    // At the same moment as the finding that is there, and after it.
    for _ in 0..2 {
        let stands = shown(&table);
        let refused = old.publish(number(99.0), table.now());
        assert_eq!(refused, Err(PublishRefused::PassIsOver));
        assert_eq!(shown(&table), stands);
        table.clock.advance(SECOND);
    }
    let age = 2 * SECOND;
    let value = &Value::Number(14.0);
    assert_eq!(table.read().state(), PointState::Ok { value, age });
}

#[test]
fn a_finding_that_cannot_be_used_makes_the_point_bad_at_once_and_the_service_hears_why() {
    let modes = Accepts::Multistate { range: Some(1..=3) };
    let text = |text: &str| Value::Text(FieldText::new(text));
    let long = text(&"x".repeat(FieldText::MAX_LEN + 1));
    let wrong_kind = BadCause::WrongKind {
        found: Kind::Boolean,
    };
    let says = BadCause::PublisherSaysBad(FieldText::new("two sources disagree"));
    let degrees = Value::Number(13.0);
    for (accepts, good, finding, cause) in [
        (SUPPLY_AIR, &degrees, number(f64::NAN), BadCause::NotFinite),
        (
            SUPPLY_AIR,
            &degrees,
            number(f64::INFINITY),
            BadCause::NotFinite,
        ),
        (
            SUPPLY_AIR,
            &degrees,
            number(80.0_f64.next_up()),
            BadCause::OutOfRange,
        ),
        (
            modes,
            &Value::Multistate(3),
            Ok(Value::Multistate(4)),
            BadCause::OutOfRange,
        ),
        (Accepts::Text, &text("on"), Ok(long), BadCause::TextTooLong),
        (SUPPLY_AIR, &degrees, Ok(Value::Boolean(true)), wrong_kind),
        (SUPPLY_AIR, &degrees, no_value("two sources disagree"), says),
    ] {
        let table = table(accepts);
        let run = Run::of(&table);
        run.publish(Ok(good.clone()), table.now()).unwrap();
        assert_eq!(table.quality(), Quality::Ok);
        table.clock.advance(SECOND);

        let taken = run.publish(finding, table.now());
        assert_eq!(taken, Ok(Taken::Bad(cause.clone())));
        let bad = |after: Duration| {
            let last = Some(LastValue {
                value: good,
                age: Some(SECOND + after),
            });
            let cause = &cause;
            assert_eq!(table.read().state(), PointState::Bad { cause, last });
        };
        bad(Duration::ZERO);
        assert_eq!(table.read().arrival().unwrap().stamp.sequence, 2);
        // It is not ok again by itself: bad until its age has passed, and stale from then on.
        table.clock.advance(AGE - INSTANT);
        bad(AGE - INSTANT);
        table.clock.advance(INSTANT);
        assert_eq!(table.quality(), Quality::Stale);
        assert_eq!(run.publish(Ok(good.clone()), table.now()), Ok(Taken::Good));
        assert_eq!(table.quality(), Quality::Ok);
    }
}

/// Three published points, of which the run has a handle for the first alone, and one of a device.
fn table_of_several() -> Table {
    Table::with_published(
        [point(4, TEMPERATURE)],
        [
            published(1, SERVICE, TEMPERATURE),
            published(2, SERVICE, Accepts::Boolean),
            published(3, OTHER, TEMPERATURE),
        ],
    )
}

#[test]
fn a_publish_that_is_refused_changes_nothing_and_uses_no_number() {
    let table = table_of_several();
    let run = Run::of(&table);
    let earlier = table.now();
    table.clock.advance(INSTANT);
    let now = table.now();
    run.publish(number(13.0), now).unwrap();
    // A clock that began with the table's and runs ahead of it.
    let ahead = SimulatedClock::starting_at(start());
    ahead.advance(2 * INSTANT);
    let cases = [
        (1, earlier, PublishRefused::Outdated(id(1))),
        (1, ahead.clock().now(), PublishRefused::AfterNow(id(1))),
        (2, now, PublishRefused::NotItsOwn(id(2))),
        (3, now, PublishRefused::NotItsOwn(id(3))),
        (4, now, PublishRefused::NotItsOwn(id(4))),
        (9, now, PublishRefused::NotItsOwn(id(9))),
    ];
    let before = shown(&table);
    for is_over in [false, true] {
        if is_over {
            run.fence.close();
        }
        for (point, found, refused) in cases {
            for finding in [number(14.0), number(f64::NAN), no_value("no answer")] {
                let answer = run.handle.publish(id(point), finding, found);
                let expected = if is_over {
                    PublishRefused::PassIsOver
                } else {
                    assert!(refused.to_string().contains(&id(point).to_string()));
                    refused
                };
                assert_eq!(answer, Err(expected));
                assert_eq!(shown(&table), before);
            }
        }
    }
    Run::of(&table).publish(number(15.0), now).unwrap();
    assert_eq!(table.read().arrival().unwrap().stamp.sequence, 2);
}

#[test]
fn a_disabled_point_takes_nothing_from_its_service_and_is_never_read_once_it_is_enabled() {
    let table = table(TEMPERATURE);
    let run = Run::of(&table);
    run.publish(number(13.0), table.now()).unwrap();
    table.intake.set_enabled(id(1), false).unwrap();
    table.clock.advance(SECOND);
    let while_disabled = table.now();
    for finding in [number(14.0), no_value("no answer")] {
        let refused = run.publish(finding, while_disabled);
        assert_eq!(refused, Err(PublishRefused::Disabled(id(1))));
        assert_eq!(table.read().state(), PointState::Disabled);
    }
    table.clock.advance(SECOND);
    table.intake.set_enabled(id(1), true).unwrap();
    let outdated = Err(PublishRefused::Outdated(id(1)));
    assert_eq!(run.publish(number(14.0), while_disabled), outdated);
    assert_eq!(table.read().state(), PointState::NeverRead);
    run.publish(number(15.0), table.now()).unwrap();
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn a_run_gets_no_handle_for_what_it_may_not_write_and_a_refusal_leaves_room_for_the_right_one() {
    let table = table_of_several();
    let right = declared(table.read().point());
    let difference = PointUnit {
        unit: Unit::DegreesCelsius,
        scale: Scale::Difference,
    };
    let fahrenheit = PointUnit {
        unit: Unit::DegreesFahrenheit,
        scale: Scale::Absolute,
    };
    let mut open = Vec::new();
    for (point, kind, unit, expected) in [
        (4, Kind::Number, right.unit, NoHandle::NotPublished(id(4))),
        (
            3,
            Kind::Number,
            right.unit,
            NoHandle::OfAnother(id(3), OTHER),
        ),
        (9, Kind::Number, right.unit, NoHandle::UnknownPoint(id(9))),
        (1, Kind::Multistate, None, NoHandle::OtherKind(id(1))),
        (2, Kind::Number, None, NoHandle::OtherKind(id(2))),
        (1, Kind::Number, None, NoHandle::OtherUnit(id(1))),
        (
            1,
            Kind::Number,
            Some(difference),
            NoHandle::OtherUnit(id(1)),
        ),
        (
            1,
            Kind::Number,
            Some(fahrenheit),
            NoHandle::OtherUnit(id(1)),
        ),
        (2, Kind::Boolean, right.unit, NoHandle::OtherUnit(id(2))),
    ] {
        let wrong = Declared {
            point: id(point),
            kind,
            unit,
        };
        let fence = Fence::default();
        // The right one beside it does not help.
        let handle = table
            .intake
            .publisher_handle(SERVICE, [right, wrong], fence.pass());
        let refused = handle.unwrap_err();
        assert_eq!(refused, expected);
        assert!(refused.to_string().contains(&id(point).to_string()));
        open.push(fence);
    }
    let over = Fence::default().pass();
    let handle = table.intake.publisher_handle(SERVICE, [right], over);
    assert_eq!(handle.unwrap_err(), NoHandle::PassIsOver);
    assert!(open.iter().all(|fence| fence.pass().is_good()));
    Run::of(&table).publish(number(13.0), table.now()).unwrap();
}

#[test]
fn a_publisher_has_one_handle_until_the_pass_of_it_is_over_and_another_publisher_has_its_own() {
    let table = table_of_several();
    let point = |number| declared(table.latest.read(id(number)).unwrap().point());
    let ask = |publisher, number, fence: &Fence| {
        let points = [point(number)];
        table
            .intake
            .publisher_handle(publisher, points, fence.pass())
    };
    let Run { fence, handle } = Run::of(&table);
    let next = Fence::default();
    // The same run, a new one, and one that asks for another point of the same publisher.
    let refused = NoHandle::StillPublishing(SERVICE);
    for (number, pass) in [(1, &fence), (1, &next), (2, &next)] {
        assert_eq!(ask(SERVICE, number, pass).unwrap_err(), refused);
    }
    let words = "the last run of device_health may still publish";
    assert_eq!(refused.to_string(), words);
    let other = ask(OTHER, 3, &next).unwrap();
    other.publish(id(3), number(1.0), table.now()).unwrap();
    // The one that has the handle goes on.
    handle.publish(id(1), number(13.0), table.now()).unwrap();
    drop(handle);
    assert_eq!(ask(SERVICE, 1, &next).unwrap_err(), refused);

    fence.close();
    let over = ask(SERVICE, 1, &fence).unwrap_err();
    assert_eq!(over, NoHandle::PassIsOver);
    let handle = ask(SERVICE, 1, &next).unwrap();
    handle.publish(id(1), number(14.0), table.now()).unwrap();
}

#[test]
fn the_drivers_side_gets_neither_a_value_nor_a_down_mark_into_a_published_point() {
    type Prepare = fn(&Table, &Run);
    let as_made: Prepare = |_, _| {};
    let prepared: [Prepare; 4] = [
        as_made,
        |table, run| drop(run.publish(number(13.0), table.now()).unwrap()),
        |table, run| drop(run.publish(no_value("no answer"), table.now()).unwrap()),
        |table, _| table.intake.set_enabled(id(1), false).unwrap(),
    ];
    let asked = |table: &Table, at| {
        let refused = Err(NotTaken::Published(id(1)));
        let mut observation = table.number(99.0);
        observation.arrived = at;
        assert_eq!(table.intake.take(id(1), observation), refused);
        let reason = FieldText::new("no answer");
        assert_eq!(table.intake.mark_down(id(1), reason, at), refused);
    };
    for prepare in prepared {
        let table = table(TEMPERATURE);
        let run = Run::of(&table);
        let earlier = table.now();
        table.clock.advance(SECOND);
        prepare(&table, &run);
        table.clock.advance(SECOND);
        let before = shown(&table);
        for at in [earlier, table.now()] {
            asked(&table, at);
            assert_eq!(shown(&table), before);
        }
        // Nor does it change the time from which on a finding counts: one from before the driver's last words is taken.
        table.intake.set_enabled(id(1), true).unwrap();
        let found = table.now();
        table.clock.advance(SECOND);
        asked(&table, table.now());
        assert_eq!(run.publish(number(14.0), found), Ok(Taken::Good));
    }
}

#[test]
fn an_age_outside_its_bounds_is_refused_for_a_published_point_alone() {
    let with_age = |age: Duration| {
        let mut point = published(1, SERVICE, TEMPERATURE);
        point.point.stale_after = age;
        let clock = SimulatedClock::starting_at(start());
        Intake::with_published([], [point], clock.clock(), START).map(|_| ())
    };
    let (shortest, longest) = (3 * SECOND, 15 * 60 * SECOND);
    assert_eq!((SHORTEST_AGE, LONGEST_AGE), (shortest, longest));
    for age in [shortest, AGE, longest] {
        assert_eq!(with_age(age), Ok(()));
    }
    let refused = InvalidPoint::AgeOutOfBounds(id(1));
    for age in [shortest - INSTANT, longest + INSTANT] {
        assert_eq!(with_age(age), Err(refused));
    }
    assert!(refused.to_string().contains(&id(1).to_string()));
    let mut of_a_device = point(1, TEMPERATURE);
    of_a_device.stale_after = INSTANT;
    Table::new([of_a_device]);
}

/// One step of a random history of a service and its point.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// The clock goes on by this many seconds.
    Pass(u64),
    /// The first run or the last one publishes a good or a bad finding, which it found this many steps of the clock ago.
    Publish {
        by_the_first: bool,
        is_good: bool,
        ago: usize,
    },
    /// The run that publishes is given up, and the next one gets its handle.
    NextRun,
    Enable(bool),
}

fn step() -> impl Strategy<Value = Step> {
    let publish = (any::<bool>(), any::<bool>(), 0..3_usize);
    prop_oneof![
        3 => select(&[0, 1, 20, 59, 60][..]).prop_map(Step::Pass),
        5 => publish.prop_map(|(by_the_first, is_good, ago)| Step::Publish {
            by_the_first,
            is_good,
            ago,
        }),
        1 => Just(Step::NextRun),
        1 => any::<bool>().prop_map(Step::Enable),
    ]
}

proptest! {
    /// Against a model that knows the last finding that was taken, and nothing else of the table.
    #[test]
    fn in_any_history_a_point_is_ok_only_by_a_good_finding_of_the_last_run_and_within_its_age(
        steps in vec(step(), 1..80),
    ) {
        let table = table(TEMPERATURE);
        let mut runs = vec![Run::of(&table)];
        // Each time that the clock had, in seconds, and the last one now.
        let mut times = vec![(0, table.now())];
        // The last finding, and the time from which on one counts.
        let (mut last, mut bound, mut is_enabled) = (None, 0, true);
        for step in steps {
            let now = times[times.len() - 1].0;
            match step {
                Step::Pass(seconds) => {
                    table.clock.advance(Duration::from_secs(seconds));
                    times.push((now + seconds, table.now()));
                }
                Step::NextRun => {
                    runs[runs.len() - 1].fence.close();
                    runs.push(Run::of(&table));
                }
                Step::Enable(to) => {
                    table.intake.set_enabled(id(1), to).unwrap();
                    if to != is_enabled {
                        last = None;
                        bound = if to { now } else { bound };
                    }
                    is_enabled = to;
                }
                Step::Publish { by_the_first, is_good, ago } => {
                    let run = if by_the_first { 0 } else { runs.len() - 1 };
                    let (at, found) = times[times.len().saturating_sub(1 + ago)];
                    let expected = if run + 1 < runs.len() {
                        Err(PublishRefused::PassIsOver)
                    } else if !is_enabled {
                        Err(PublishRefused::Disabled(id(1)))
                    } else if at < bound {
                        Err(PublishRefused::Outdated(id(1)))
                    } else {
                        (last, bound) = (Some((at, is_good)), at);
                        Ok(is_good)
                    };
                    let finding = if is_good { number(13.0) } else { no_value("no answer") };
                    let taken = runs[run].publish(finding, found);
                    prop_assert_eq!(taken.map(|taken| taken == Taken::Good), expected);
                }
            }
            let now = times[times.len() - 1].0;
            let expected = match last {
                _ if !is_enabled => Quality::Disabled,
                None => Quality::NeverRead,
                Some((at, _)) if now - at >= AGE.as_secs() => Quality::Stale,
                Some((_, true)) => Quality::Ok,
                Some((_, false)) => Quality::Bad,
            };
            prop_assert_eq!(table.quality(), expected);
        }
    }
}
