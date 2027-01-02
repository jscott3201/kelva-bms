//! A number whose unit a person has stated, because the device does not say it.

use proptest::prelude::*;

use super::*;

/// What a device says about the unit of a number.
type Given = Result<Option<DeviceUnit>, ReadProblem>;

/// What becomes of a number.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Found {
    /// Ok, and nothing is said of its unit.
    Read,
    /// Ok, with the mark that its unit was stated and not read.
    Stated,
    Bad,
}

/// What the device says, and what becomes of the number when nobody has stated the unit and when somebody has.
type Row = (Given, Found, Found);

const fn code(code: u32) -> Given {
    Ok(Some(DeviceUnit::Bacnet(code)))
}

const fn refused(error: BacnetError) -> Given {
    Err(ReadProblem::Refused(ProtocolError::Bacnet(error)))
}

/// The object has no such property.
const NO_SUCH_PROPERTY: Given = refused(BacnetError::Error { class: 2, code: 32 });
const NO_UNITS: Given = code(95);
const NOT_ASKED: Given = Err(ReadProblem::NotAsked);

/// Everything in which a device says nothing about the unit, and nothing else.
const SILENT: [Given; 3] = [NO_UNITS, NO_SUCH_PROPERTY, NOT_ASKED];

/// Each way in which the read of the unit fails.
const FAILED: [Given; 7] = [
    Err(ReadProblem::LeftOut),
    Err(ReadProblem::Undecodable),
    Err(ReadProblem::WrongType { found: "a date" }),
    // Read-access-denied.
    refused(BacnetError::Error { class: 2, code: 27 }),
    // Unknown-object.
    refused(BacnetError::Error { class: 1, code: 31 }),
    // The same number as unknown-property has, and another meaning.
    refused(BacnetError::Reject(32)),
    refused(BacnetError::Abort(32)),
];

fn number_in(unit: &str, scale: Scale, unit_is_stated: bool) -> Accepts {
    let unit = Unit::from_code(unit).unwrap();
    Accepts::Number {
        unit: Some(PointUnit { unit, scale }),
        unit_is_stated,
        range: Some(-40.0..=80.0),
    }
}

fn stated_celsius() -> Accepts {
    number_in("DEG_C", Scale::Absolute, true)
}

impl Table {
    /// Takes a number of which the device says this about the unit.
    fn take_in(&self, number: f64, unit: Given) {
        self.take(Sample {
            unit,
            ..self.sample(contract::Value::Number(number))
        });
    }

    fn found(&self) -> Found {
        let is_stated = self.latest.read(id(1)).unwrap().unit_stated_not_read();
        match self.quality() {
            Quality::Ok if is_stated => Found::Stated,
            Quality::Ok => Found::Read,
            Quality::Bad => Found::Bad,
            other => panic!("{other:?}"),
        }
    }

    /// The last good value, beside a quality that is not ok, and whether it has the mark.
    fn last_good(&self) -> Option<(Value, bool)> {
        let reading = self.latest.read(id(1)).unwrap();
        let (PointState::Bad { last, .. }
        | PointState::Stale { last }
        | PointState::Down { last, .. }) = reading.state()
        else {
            panic!("{reading:?}");
        };
        last.map(|last| (last.value.clone(), reading.unit_stated_not_read()))
    }
}

/// The table of the note "When a number is taken", for a reading, a difference, a percentage and a ratio.
#[test]
fn each_answer_about_the_unit_counts_as_the_table_of_the_note_says_stated_and_not() {
    use Found::{Bad, Read, Stated};
    let absolute = Scale::Absolute;
    let own: [(&str, Scale, &[Row]); 4] = [
        (
            "DEG_C",
            absolute,
            &[
                (code(62), Read, Read),
                // The units of a difference, its own among them.
                (code(121), Bad, Bad),
                (code(120), Bad, Bad),
                (code(64), Bad, Bad),
                (code(98), Bad, Bad),
                (code(65_000), Bad, Bad),
                (NO_UNITS, Bad, Stated),
            ],
        ),
        (
            "DEG_C",
            Scale::Difference,
            &[
                // The plain unit, as devices give it for a setpoint adjustment.
                (code(62), Read, Read),
                (code(121), Read, Read),
                (code(120), Bad, Bad),
                (code(64), Bad, Bad),
                (code(65_000), Bad, Bad),
                (NO_UNITS, Bad, Stated),
            ],
        ),
        (
            "PERCENT",
            absolute,
            &[
                (code(98), Read, Read),
                // Relative humidity is a percentage too.
                (code(29), Read, Read),
                (code(62), Bad, Bad),
                (NO_UNITS, Bad, Stated),
            ],
        ),
        (
            "UNITLESS",
            absolute,
            &[
                // Its own code, and no silence.
                (NO_UNITS, Read, Read),
                (code(98), Bad, Bad),
                (code(29), Bad, Bad),
            ],
        ),
    ];
    // What is the same for every unit.
    let of_any = [
        (NO_SUCH_PROPERTY, Bad, Stated),
        (NOT_ASKED, Bad, Stated),
        // The protocol knows no units. Nobody had to state one.
        (Ok(None), Read, Read),
    ];
    let failed = FAILED.map(|given| (given, Bad, Bad));
    for (unit, scale, rows) in own {
        for (given, unstated, stated) in rows.iter().chain(&of_any).chain(&failed) {
            for (unit_is_stated, expected) in [(false, *unstated), (true, *stated)] {
                let table = Table::of(number_in(unit, scale, unit_is_stated));
                table.take_in(21.5, *given);
                let at = format!("{given:?} at {unit}, {scale:?}, stated: {unit_is_stated}");
                assert_eq!(table.found(), expected, "{at}");
                if expected == Bad {
                    assert_eq!(table.last_good(), None, "{at}");
                } else {
                    assert_eq!(table.value(), Some(Value::Number(21.5)), "{at}");
                }
            }
        }
    }
}

/// Nothing is compared there, and nothing can be stated.
#[test]
fn a_point_without_a_unit_takes_a_number_whatever_is_said_of_its_unit_and_never_has_the_mark() {
    for given in SILENT.iter().chain(&FAILED).chain(&[code(62), Ok(None)]) {
        let table = Table::of(PLAIN_NUMBER);
        table.take_in(21.5, *given);
        assert_eq!(table.found(), Found::Read, "{given:?}");
    }
}

/// Every code for every unit: a code that the register has is the unit, and "no-units" is the only one that says nothing.
#[test]
fn a_statement_gives_way_to_every_code_that_names_a_unit() {
    for (name, of_a_reading, of_a_difference) in TAKEN {
        for (scale, taken) in [
            (Scale::Absolute, of_a_reading),
            (Scale::Difference, of_a_difference),
        ] {
            let table = Table::of(number_in(name, scale, true));
            for number in (0..=300).chain([511, 47_808, 65_536 + 95, u32::MAX]) {
                table.take_in(21.5, code(number));
                let expected = match number {
                    number if taken.contains(&number) => Found::Read,
                    95 => Found::Stated,
                    _ => Found::Bad,
                };
                assert_eq!(table.found(), expected, "{number} at {name}, {scale:?}");
            }
        }
    }
}

/// Every error, every Reject and every Abort that a device can answer with. Only the error code unknown-property says that
/// the object has no such property, and it says that whatever class comes with it.
#[test]
fn a_statement_cures_no_failed_read_of_the_unit() {
    let table = Table::of(stated_celsius());
    let unstated = Table::of(number_in("DEG_C", Scale::Absolute, false));
    for class in [0, 1, 2, 5, 65_535] {
        for code in (0..=300).chain([65_535]) {
            table.take_in(21.5, refused(BacnetError::Error { class, code }));
            let expected = if code == 32 {
                Found::Stated
            } else {
                Found::Bad
            };
            assert_eq!(table.found(), expected, "class {class}, code {code}");
        }
    }
    let of_a_reason = |reason| [BacnetError::Reject(reason), BacnetError::Abort(reason)];
    let others = (0..=u8::MAX).flat_map(of_a_reason).map(refused);
    for given in others.chain(FAILED) {
        for table in [&table, &unstated] {
            table.take_in(21.5, given);
            assert_eq!(table.found(), Found::Bad, "{given:?}");
        }
        // It says the same as without the statement, which has nothing to do with it.
        assert_eq!(table.unreadable(), unstated.unreadable());
        assert!(table.unreadable().contains("is not known"), "{given:?}");
    }
}

/// A device can be set up anew or replaced between two reads.
#[test]
fn each_reading_is_judged_alone_when_the_device_changes_what_it_says() {
    let (celsius, fahrenheit) = (code(62), code(64));
    let table = Table::of(stated_celsius());
    let unstated = Table::of(number_in("DEG_C", Scale::Absolute, false));
    let good = |number, is_stated| Some((Value::Number(number), is_stated));
    for (number, given, expected, last_good, without) in [
        (13.0, NO_UNITS, Found::Stated, None, Found::Bad),
        // It begins to say the unit, and stops again.
        (14.0, celsius, Found::Read, None, Found::Read),
        (15.0, NO_SUCH_PROPERTY, Found::Stated, None, Found::Bad),
        // It begins to say another one. The number before that keeps the mark.
        (59.0, fahrenheit, Found::Bad, good(15.0, true), Found::Bad),
        (60.0, FAILED[0], Found::Bad, good(15.0, true), Found::Bad),
        (16.0, celsius, Found::Read, None, Found::Read),
        (61.0, fahrenheit, Found::Bad, good(16.0, false), Found::Bad),
        (17.0, NOT_ASKED, Found::Stated, None, Found::Bad),
    ] {
        table.take_in(number, given);
        unstated.take_in(number, given);
        assert_eq!(table.found(), expected, "{number}");
        assert_eq!(unstated.found(), without, "{number}");
        if expected == Found::Bad {
            assert_eq!(table.last_good(), last_good, "{number}");
            let why = table.unreadable();
            assert!(!why.contains("stated"), "{why}");
        } else {
            assert_eq!(table.value(), Some(Value::Number(number)));
        }
    }
}

#[test]
fn a_refused_value_never_gets_the_mark_and_never_takes_it_from_the_last_good_one() {
    // Not finite, outside the range of the point, and no number at all.
    let refused = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 80.5, -40.5]
        .map(contract::Value::Number)
        .into_iter()
        .chain([contract::Value::Boolean(true)]);
    for value in refused {
        let table = Table::of(stated_celsius());
        let take_refused = |unit| {
            let sample = table.sample(value.clone());
            table.take(Sample { unit, ..sample });
            assert!(!matches!(table.cause(), BadCause::Unreadable(_)));
        };
        take_refused(NO_UNITS);
        assert_eq!(table.found(), Found::Bad, "{value:?}");
        let reading = table.latest.read(id(1)).unwrap();
        assert!(!reading.unit_stated_not_read(), "{value:?}");
        for (number, given, is_stated) in [(13.0, NO_UNITS, true), (14.0, code(62), false)] {
            table.take_in(number, given);
            let last_good = Some((Value::Number(number), is_stated));
            for unit in [NO_UNITS, code(62)] {
                take_refused(unit);
                assert_eq!(table.last_good(), last_good, "{value:?} in {unit:?}");
            }
        }
    }
    // An answer without a value is no number in any unit.
    let table = Table::of(stated_celsius());
    table.take(Sample {
        value: Err(ReadProblem::LeftOut),
        unit: NOT_ASKED,
        ..table.sample(contract::Value::Number(0.0))
    });
    assert_eq!((table.found(), table.last_good()), (Found::Bad, None));
}

#[test]
fn the_mark_stays_with_the_value_through_stale_and_down_and_goes_with_it() {
    let table = Table::of(stated_celsius());
    let is_marked = || table.latest.read(id(1)).unwrap().unit_stated_not_read();
    assert!(!is_marked());
    table.take_in(13.0, NO_UNITS);
    let marked = Some((Value::Number(13.0), true));
    table.clock.advance(15 * SECOND);
    assert_eq!(
        (table.quality(), table.last_good()),
        (Quality::Stale, marked.clone())
    );
    table.down(DownReason::NoAnswer { missed: 3 }, table.now());
    assert_eq!(
        (table.quality(), table.last_good()),
        (Quality::Down, marked)
    );
    // A point that changes loses its value, and the mark with it.
    for (enabled, quality) in [(false, Quality::Disabled), (true, Quality::Down)] {
        table.intake.set_enabled(id(1), enabled).unwrap();
        assert_eq!((table.quality(), is_marked()), (quality, false));
    }
    table.take_in(14.0, code(62));
    assert_eq!(table.found(), Found::Read);
}

/// What can come next for a point with a statement.
#[derive(Clone, Copy, Debug)]
enum Step {
    Reading(f64, Given),
    Wait,
    Down,
}

fn step() -> impl Strategy<Value = Step> {
    let given = prop_oneof![
        prop::sample::select(SILENT.to_vec()),
        prop::sample::select(FAILED.to_vec()),
        prop::sample::select(vec![code(62), code(64), code(121), Ok(None)]),
    ];
    let number = prop_oneof![4 => -40.0..80.0, 1 => Just(f64::NAN), 1 => Just(99.0)];
    prop_oneof![
        6 => (number, given).prop_map(|(number, given)| Step::Reading(number, given)),
        1 => Just(Step::Wait),
        1 => Just(Step::Down),
    ]
}

proptest! {
    /// Whatever comes, the mark that is shown is that of the value that is shown.
    #[test]
    fn the_mark_is_always_that_of_the_value_beside_it(steps in prop::collection::vec(step(), 1..24)) {
        let table = Table::of(stated_celsius());
        let mut shown = None;
        for step in steps {
            match step {
                Step::Reading(number, given) => {
                    table.take_in(number, given);
                    let is_named = [code(62), Ok(None)].contains(&given);
                    if (-40.0..=80.0).contains(&number) && (is_named || SILENT.contains(&given)) {
                        shown = Some((Value::Number(number), !is_named));
                    }
                }
                Step::Wait => table.clock.advance(4 * SECOND),
                Step::Down => table.down(DownReason::NoAnswer { missed: 3 }, table.now()),
            }
            let found = match table.value() {
                Some(value) => Some((value, table.found() == Found::Stated)),
                None if table.quality() == Quality::NeverRead => None,
                None => table.last_good(),
            };
            prop_assert_eq!(&found, &shown, "after {:?}", step);
        }
    }
}
