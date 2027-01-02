//! What becomes of each thing that a driver can report.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::{Moment, SimulatedClock};
use kelva_base::id::PointId;
use kelva_base::supervision::Heartbeat;
use kelva_drivers::contract::{
    self, BacnetError, DeviceText, DeviceUnit, Down, DownReason, Flags, ProtocolError, ReadProblem,
    Sample, Update, Updates,
};
use kelva_points::collection::{Collector, Counts};
use kelva_points::point::{Accepts, Kind, Point, PointUnit, Scale, Unit};
use kelva_points::sample::{BadCause, DeviceFlags, Value, Via};
use kelva_points::table::{Intake, LatestValues, PointState, Quality};
use kelva_points::text::FieldText;

mod stated_unit;

const SECOND: Duration = Duration::from_secs(1);

const CELSIUS: Accepts = Accepts::Number {
    unit: Some(PointUnit {
        unit: Unit::DegreesCelsius,
        scale: Scale::Absolute,
    }),
    unit_is_stated: false,
    range: None,
};

const PLAIN_NUMBER: Accepts = Accepts::Number {
    unit: None,
    unit_is_stated: false,
    range: None,
};

fn id(number: u8) -> PointId {
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// A table with the one point 1, and the collector that fills it.
struct Table {
    clock: SimulatedClock,
    intake: Intake,
    latest: LatestValues,
    collector: Collector,
}

impl Table {
    fn of(accepts: Accepts) -> Self {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
        let point = Point {
            id: id(1),
            name: FieldText::new("Supply air temperature"),
            accepts,
            stale_after: 15 * SECOND,
            enabled: true,
        };
        let intake = Intake::new([point], clock.clock(), 1).unwrap();
        Self {
            latest: intake.latest_values(),
            collector: Collector::new(intake.clone(), Heartbeat::default()),
            clock,
            intake,
        }
    }

    fn now(&self) -> Moment {
        self.clock.clock().now()
    }

    /// A sample of point 1 that arrives now, with nothing said beside the value.
    fn sample(&self, value: contract::Value) -> Sample {
        Sample {
            point: id(1),
            value: Ok(value),
            unit: Ok(None),
            flags: None,
            arrived: self.now(),
            device_time: None,
            via: contract::Via::Poll,
        }
    }

    fn take(&self, sample: Sample) {
        self.collector.take(Update::Sample(sample));
    }

    fn down(&self, reason: DownReason, at: Moment) {
        self.collector.take(Update::Down(Down {
            point: id(1),
            reason,
            is_alone: false,
            at,
        }));
    }

    fn value(&self) -> Option<Value> {
        match self.latest.read(id(1)).unwrap().state() {
            PointState::Ok { value, .. } => Some(value.clone()),
            _ => None,
        }
    }

    fn quality(&self) -> Quality {
        self.latest.read(id(1)).unwrap().quality()
    }

    /// Why point 1 is bad.
    fn cause(&self) -> BadCause {
        match self.latest.read(id(1)).unwrap().state() {
            PointState::Bad { cause, .. } => cause.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// Why point 1 has no readable value, in words.
    fn unreadable(&self) -> String {
        match self.cause() {
            BadCause::Unreadable(text) => text.as_str().to_owned(),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn each_kind_of_value_arrives_as_it_was_sent() {
    let text = DeviceText::new("Occupied", 64);
    for (accepts, sent, taken) in [
        (
            PLAIN_NUMBER,
            contract::Value::Number(-21.5),
            Value::Number(-21.5),
        ),
        (
            Accepts::Boolean,
            contract::Value::Boolean(true),
            Value::Boolean(true),
        ),
        (
            Accepts::Multistate { range: None },
            contract::Value::Multistate(u64::MAX),
            Value::Multistate(u64::MAX),
        ),
        (
            Accepts::Text,
            contract::Value::Text(text),
            Value::Text(FieldText::new("Occupied")),
        ),
    ] {
        let table = Table::of(accepts);
        table.take(table.sample(sent));
        assert_eq!(table.value(), Some(taken));
        assert_eq!(table.collector.counts().samples, 1);
    }
}

#[test]
fn how_and_when_a_sample_came_is_kept_however_long_it_waited() {
    for (sent, kept) in [
        (contract::Via::FirstRead, Via::FirstRead),
        (contract::Via::Notification, Via::Notification),
        (contract::Via::Poll, Via::Poll),
        (contract::Via::CheckRead, Via::CheckRead),
    ] {
        let table = Table::of(PLAIN_NUMBER);
        let sample = Sample {
            via: sent,
            ..table.sample(contract::Value::Number(1.0))
        };
        let arrived = sample.arrived;
        table.clock.advance(16 * SECOND);
        table.take(sample);
        // It was in a queue for longer than its point's values last.
        assert_eq!(table.quality(), Quality::Stale);
        let reading = table.latest.read(id(1)).unwrap();
        let arrival = reading.arrival().unwrap();
        assert_eq!((arrival.via, arrival.received), (kept, arrived.monotonic()));
        assert_eq!(arrival.stamp.time, arrived.civil());
    }
}

#[test]
fn flags_arrive_one_by_one_and_change_no_quality_and_none_is_not_the_same_as_clear() {
    let sent = |bits: [bool; 4]| Flags {
        in_alarm: bits[0],
        fault: bits[1],
        overridden: bits[2],
        out_of_service: bits[3],
    };
    let kept = |bits: [bool; 4]| DeviceFlags {
        in_alarm: bits[0],
        fault: bits[1],
        overridden: bits[2],
        out_of_service: bits[3],
    };
    let table = Table::of(PLAIN_NUMBER);
    let flags_of = |flags| {
        table.take(Sample {
            flags,
            ..table.sample(contract::Value::Number(1.0))
        });
        assert_eq!(table.quality(), Quality::Ok);
        let reading = table.latest.read(id(1)).unwrap();
        reading.arrival().unwrap().flags
    };
    for set in 0..4 {
        let bits = std::array::from_fn(|bit| bit == set);
        assert_eq!(flags_of(Some(sent(bits))), Some(kept(bits)));
    }
    assert_eq!(flags_of(Some(sent([false; 4]))), Some(kept([false; 4])));
    assert_eq!(flags_of(None), None);
}

#[test]
fn a_number_in_another_unit_than_the_points_is_bad_and_never_taken_as_it_is() {
    let fahrenheit = DeviceUnit::Bacnet(64);
    let table = Table::of(CELSIUS);
    let in_unit = |unit, value| Sample {
        unit,
        ..table.sample(value)
    };
    table.take(in_unit(
        Ok(Some(DeviceUnit::Bacnet(62))),
        contract::Value::Number(13.0),
    ));
    assert_eq!(table.value(), Some(Value::Number(13.0)));

    table.take(in_unit(Ok(Some(fahrenheit)), contract::Value::Number(55.4)));
    assert!(table.unreadable().contains("°F"));
    for unknown in [0, 95, 65_000, u32::MAX] {
        let unit = Ok(Some(DeviceUnit::Bacnet(unknown)));
        table.take(in_unit(unit, contract::Value::Number(13.0)));
        assert_eq!(table.quality(), Quality::Bad, "{unknown}");
    }
    // A value that has no unit in its protocol leaves the one that the point declares.
    table.take(in_unit(Ok(None), contract::Value::Number(13.0)));
    assert_eq!(table.quality(), Quality::Ok);
    // What is wrong with the value itself is told before its unit.
    table.take(in_unit(
        Ok(Some(fahrenheit)),
        contract::Value::Boolean(true),
    ));
    let found = Kind::Boolean;
    assert_eq!(table.cause(), BadCause::WrongKind { found });

    // A point that declares no unit has nothing to contradict.
    let table = Table::of(PLAIN_NUMBER);
    table.take(Sample {
        unit: Ok(Some(fahrenheit)),
        ..table.sample(contract::Value::Number(55.4))
    });
    assert_eq!(table.value(), Some(Value::Number(55.4)));
}

/// The codes that the units note names for each unit: those that a reading takes, and those that a difference does.
/// They stand here once more, so that a code that moves in the register does not move the test along.
const TAKEN: [(&str, &[u32], &[u32]); 25] = [
    ("DEG_C", &[62], &[62, 121]),
    ("DEG_F", &[64], &[64, 120]),
    ("K", &[63], &[63, 121]),
    ("PA", &[53], &[53]),
    ("KiloPA", &[54], &[54]),
    ("PSI", &[56], &[56]),
    ("IN_H2O", &[58], &[58]),
    ("M3-PER-SEC", &[85], &[85]),
    ("M3-PER-HR", &[135], &[135]),
    ("L-PER-SEC", &[87], &[87]),
    ("FT3-PER-MIN", &[84], &[84]),
    ("GAL_US-PER-MIN", &[89], &[89]),
    ("M-PER-SEC", &[74], &[74]),
    ("FT-PER-MIN", &[77], &[77]),
    ("W", &[47], &[47]),
    ("KiloW", &[48], &[48]),
    ("BTU_IT-PER-HR", &[50], &[50]),
    ("TON_FG", &[52], &[52]),
    ("KiloW-HR", &[19], &[19]),
    ("THM_US", &[21], &[21]),
    ("M3", &[80], &[80]),
    ("GAL_US", &[83], &[83]),
    // The only unit for which "no units" is the right answer of a device.
    ("UNITLESS", &[95], &[95]),
    ("PERCENT", &[98, 29], &[98, 29]),
    ("PPM", &[96], &[96]),
];

/// Every code up to 300, where the standard has those up to 255 and the makers the rest, and a few far beyond. The standard
/// goes on at 47,808. The one after it here ends in the same 16 bits as 62, which is °C.
#[test]
fn a_number_is_taken_as_it_is_under_a_code_of_its_points_unit_and_scale_and_is_bad_under_any_other()
{
    assert!(
        TAKEN
            .iter()
            .map(|row| row.0)
            .eq(Unit::ALL.iter().map(|unit| unit.code()))
    );
    let far = [
        511,
        47_808,
        65_536 + 62,
        65_000,
        65_535,
        4_194_303,
        u32::MAX,
    ];
    let codes = || (0..=300).chain(far);
    for (name, of_a_reading, of_a_difference) in TAKEN {
        let unit = Unit::from_code(name).unwrap();
        for (scale, taken) in [
            (Scale::Absolute, of_a_reading),
            (Scale::Difference, of_a_difference),
        ] {
            let table = Table::of(Accepts::Number {
                unit: Some(PointUnit { unit, scale }),
                unit_is_stated: false,
                range: None,
            });
            for code in codes() {
                // Another number each time, so that no earlier one passes for it.
                let number = 0.1 + f64::from(code);
                table.take(Sample {
                    unit: Ok(Some(DeviceUnit::Bacnet(code))),
                    ..table.sample(contract::Value::Number(number))
                });
                if taken.contains(&code) {
                    let value = Some(Value::Number(number));
                    assert_eq!(table.value(), value, "{code} at {name}, {scale:?}");
                } else {
                    let why = table.unreadable();
                    assert!(
                        why.contains("not the point's unit"),
                        "{code} at {name}: {why}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_number_whose_unit_is_not_known_is_bad_where_the_point_declares_one() {
    let error = BacnetError::Error { class: 2, code: 27 };
    let problems = [
        ReadProblem::LeftOut,
        ReadProblem::NotAsked,
        ReadProblem::Undecodable,
        ReadProblem::WrongType { found: "a date" },
        ReadProblem::Refused(ProtocolError::Bacnet(error)),
    ];
    for problem in problems {
        let of_a_point = |accepts, value| {
            let table = Table::of(accepts);
            table.take(Sample {
                unit: Err(problem),
                ..table.sample(value)
            });
            table
        };
        let table = of_a_point(CELSIUS, contract::Value::Number(55.4));
        let text = table.unreadable();
        assert!(
            text.contains("the unit of the value is not known"),
            "{text}"
        );
        assert!(text.contains(&problem.to_string()), "{text}");

        // Nothing depends on a unit that nobody declared, or on that of a state.
        let table = of_a_point(PLAIN_NUMBER, contract::Value::Number(55.4));
        assert_eq!(table.value(), Some(Value::Number(55.4)));
        let table = of_a_point(Accepts::Boolean, contract::Value::Boolean(true));
        assert_eq!(table.value(), Some(Value::Boolean(true)));
    }
}

#[test]
fn a_point_that_is_down_alone_says_so() {
    let table = Table::of(PLAIN_NUMBER);
    let reason = DownReason::NoAnswer { missed: 4 };
    table.collector.take(Update::Down(Down {
        point: id(1),
        reason,
        is_alone: true,
        at: table.now(),
    }));
    let reading = table.latest.read(id(1)).unwrap();
    let PointState::Down { reason, .. } = reading.state() else {
        panic!("{reading:?}");
    };
    let expected = "the device did not answer 4 requests in a row, for this point alone";
    assert_eq!(reason.as_str(), expected);
}

#[test]
fn what_is_not_a_usable_value_is_bad_with_its_cause() {
    let table = Table::of(CELSIUS);
    for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        table.take(table.sample(contract::Value::Number(number)));
        assert_eq!(table.cause(), BadCause::NotFinite);
    }
    let error = BacnetError::Error { class: 2, code: 27 };
    for (problem, word) in [
        (
            ReadProblem::Refused(ProtocolError::Bacnet(error)),
            "read-access-denied",
        ),
        (ReadProblem::LeftOut, "left it out"),
        (ReadProblem::Undecodable, "does not decode"),
        (ReadProblem::WrongType { found: "a date" }, "a date"),
    ] {
        table.take(Sample {
            value: Err(problem),
            ..table.sample(contract::Value::Number(0.0))
        });
        assert!(table.unreadable().contains(word), "{problem:?}");
    }
    // They are samples all the same: the device answered.
    assert_eq!(table.collector.counts().samples, 7);
}

#[test]
fn text_is_cleaned_and_the_beginning_of_a_text_is_never_taken_for_the_whole() {
    let table = Table::of(Accepts::Text);
    let take = |raw: &str, longest| {
        let text = DeviceText::new(raw, longest);
        table.take(table.sample(contract::Value::Text(text)));
    };
    take("\u{1b}[2Jfan\non\u{202E}", 1_024);
    let cleaned = FieldText::new("\u{FFFD}[2Jfan\u{FFFD}on\u{FFFD}");
    assert_eq!(table.value(), Some(Value::Text(cleaned)));

    // Too long for the table, and cut by the driver to less than the table could hold.
    let long = "x".repeat(2_000);
    take(&long, 1_024);
    assert_eq!(table.cause(), BadCause::TextTooLong);
    take(&long, 100);
    assert!(table.unreadable().contains("too long"));
    take(&"x".repeat(FieldText::MAX_LEN), 1_024);
    assert_eq!(table.quality(), Quality::Ok);
}

#[test]
fn a_silent_device_takes_its_point_down_with_the_reason_and_the_next_sample_ends_it() {
    let table = Table::of(PLAIN_NUMBER);
    // A point that nobody ever read is down with its cause, and not merely never read.
    table.down(DownReason::NoAnswer { missed: 3 }, table.now());
    assert_eq!(table.quality(), Quality::Down);
    table.take(table.sample(contract::Value::Number(1.0)));
    assert_eq!(table.quality(), Quality::Ok);

    table.clock.advance(SECOND);
    let silent = table.now();
    table.down(DownReason::NoAnswer { missed: 3 }, silent);
    table.down(DownReason::Replaced, silent);
    let reading = table.latest.read(id(1)).unwrap();
    let PointState::Down { reason, at, last } = reading.state() else {
        panic!("{reading:?}");
    };
    assert!(reason.as_str().contains("another device"), "{reason:?}");
    assert_eq!(at, silent);
    assert_eq!(last.unwrap().value, &Value::Number(1.0));
    let Counts { samples, downs, .. } = table.collector.counts();
    assert_eq!((samples, downs), (1, 3));
}

#[test]
fn what_the_table_refuses_is_counted_by_reason_and_changes_nothing() {
    let table = Table::of(PLAIN_NUMBER);
    let early = table.sample(contract::Value::Number(1.0));
    table.clock.advance(SECOND);
    table.take(table.sample(contract::Value::Number(2.0)));

    table.take(early.clone());
    table.down(DownReason::NoRoute, early.arrived);
    // From a driver on a clock that runs ahead of the table's.
    let ahead = SimulatedClock::starting_at(UNIX_EPOCH);
    ahead.advance(60 * SECOND);
    table.take(Sample {
        arrived: ahead.clock().now(),
        ..early.clone()
    });
    table.take(Sample {
        point: id(9),
        ..table.sample(contract::Value::Number(3.0))
    });
    assert_eq!(table.value(), Some(Value::Number(2.0)));

    table.intake.set_enabled(id(1), false).unwrap();
    table.take(table.sample(contract::Value::Number(3.0)));
    assert_eq!(table.quality(), Quality::Disabled);
    let expected = Counts {
        samples: 1,
        outdated: 2,
        after_now: 1,
        unknown: 1,
        disabled: 1,
        ..Counts::default()
    };
    assert_eq!(table.collector.counts(), expected);
}

#[test]
fn a_down_mark_of_a_disabled_point_is_taken_and_shows_with_its_reason_once_it_is_enabled() {
    let table = Table::of(PLAIN_NUMBER);
    table.take(table.sample(contract::Value::Number(1.0)));
    table.intake.set_enabled(id(1), false).unwrap();
    table.clock.advance(SECOND);
    let silent = table.now();
    table.down(DownReason::NoAnswer { missed: 3 }, silent);
    // Another device answers in its place while the point is disabled.
    table.clock.advance(SECOND);
    let replaced = table.now();
    table.down(DownReason::Replaced, replaced);
    assert_eq!(table.quality(), Quality::Disabled);
    let counts = table.collector.counts();
    assert_eq!((counts.downs, counts.disabled), (2, 0));

    table.clock.advance(SECOND);
    table.intake.set_enabled(id(1), true).unwrap();
    let reading = table.latest.read(id(1)).unwrap();
    let PointState::Down { reason, at, last } = reading.state() else {
        panic!("{reading:?}");
    };
    assert!(reason.as_str().contains("another device"), "{reason:?}");
    assert_eq!((at, last), (replaced, None));
    // The driver does not tell it again, and the next answer of the device ends it.
    table.take(table.sample(contract::Value::Number(2.0)));
    assert_eq!(table.value(), Some(Value::Number(2.0)));
}

#[test]
fn a_late_down_mark_that_the_collector_hands_over_is_counted_as_taken_and_shown() {
    let table = Table::of(PLAIN_NUMBER);
    table.intake.set_enabled(id(1), false).unwrap();
    table.clock.advance(SECOND);
    let found = table.now();
    table.clock.advance(SECOND);
    table.intake.set_enabled(id(1), true).unwrap();
    table.down(DownReason::NoAnswer { missed: 3 }, found);
    let counts = table.collector.counts();
    assert_eq!((counts.downs, counts.outdated), (1, 0));
    let reading = table.latest.read(id(1)).unwrap();
    let PointState::Down { reason, at, last } = reading.state() else {
        panic!("{reading:?}");
    };
    assert!(reason.as_str().contains("did not answer 3"), "{reason:?}");
    assert_eq!((at, last), (found, None));
}

#[test]
fn a_devices_own_clock_decides_nothing_and_one_that_is_fast_is_counted() {
    let table = Table::of(PLAIN_NUMBER);
    let now = table.now().civil();
    let times: [(Option<SystemTime>, u64); 5] = [
        (None, 0),
        (Some(now), 0),
        (Some(UNIX_EPOCH), 0),
        (Some(now + 3_600 * SECOND), 1),
        (Some(now + SECOND), 2),
    ];
    for (count, (device_time, ahead)) in (1..).zip(times) {
        table.take(Sample {
            device_time,
            ..table.sample(contract::Value::Number(f64::from(count)))
        });
        assert_eq!(table.value(), Some(Value::Number(f64::from(count))));
        assert_eq!(table.collector.counts().device_ahead, ahead);
    }
    assert_eq!(table.collector.counts().furthest_ahead, 3_600 * SECOND);
    // It ages by its arrival.
    table.clock.advance(15 * SECOND);
    assert_eq!(table.quality(), Quality::Stale);
}

#[tokio::test(start_paused = true)]
async fn a_stream_is_taken_in_to_its_end() {
    let table = Table::of(PLAIN_NUMBER);
    let (sink, mut updates) = Updates::channel();
    let update = |number| Update::Sample(table.sample(contract::Value::Number(number)));
    assert!(sink.send(update(1.0)));
    assert!(sink.send(update(2.0)));
    drop(sink);
    table.collector.run(&mut updates).await;
    assert_eq!(table.value(), Some(Value::Number(2.0)));
    // The first gave way to the second before anyone looked.
    assert_eq!(table.collector.counts().samples, 1);
    assert_eq!(updates.superseded(), 1);
}
