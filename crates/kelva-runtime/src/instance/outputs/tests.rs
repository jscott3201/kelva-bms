//! An answer of the engine is read whole when it fits the program, and nothing of it is read when it
//! does not. The values here are made up: the engine at the pin never gives such an answer for a
//! program that it loaded.

use proptest::prelude::*;

use super::*;

use oce_api::{EnumClassId, Value as EngineValue};

fn port(name: &str, kind: Kind) -> Port {
    Port {
        name: name.into(),
        kind,
    }
}

/// The outputs of the made-up rule, in the engine's order: `yFault` first, then two numbers.
fn ports() -> Vec<Port> {
    vec![
        port("yFault", Kind::Boolean),
        port("yRatio", Kind::Number),
        port("yTime", Kind::Number),
    ]
}

/// Where `yFault` is in [`ports`].
const FAULT: usize = 0;

fn read_all(ports: &[Port], fault: usize, values: &[EngineValue]) -> Result<Read, Misfit> {
    read(ports, fault, values.len(), |slot| values.get(slot))
}

fn fitting() -> Vec<EngineValue> {
    vec![
        EngineValue::Boolean(true),
        EngineValue::Real(0.5),
        EngineValue::Real(5.0),
    ]
}

#[test]
fn an_answer_that_fits_is_read_whole_and_in_the_programs_order() {
    let read = read_all(&ports(), FAULT, &fitting()).unwrap();
    let output = |name: &str, value| Output {
        name: name.into(),
        value,
    };
    assert_eq!(
        read,
        Read {
            outputs: vec![
                output("yFault", Value::Boolean(true)),
                output("yRatio", Value::Number(0.5)),
                output("yTime", Value::Number(5.0)),
            ],
            fault: true,
        }
    );
    let mut clear = fitting();
    clear[0] = EngineValue::Boolean(false);
    assert!(!read_all(&ports(), FAULT, &clear).unwrap().fault);
}

#[test]
fn an_answer_with_too_few_values_names_the_first_output_that_has_none() {
    for (given, missing) in [(0, "yFault"), (1, "yRatio"), (2, "yTime")] {
        let values = &fitting()[..given];
        let expected = Misfit::TooFew {
            missing: missing.into(),
            given,
            declared: 3,
        };
        assert_eq!(read_all(&ports(), FAULT, values), Err(expected), "{given}");
    }
}

#[test]
fn an_answer_with_more_values_than_the_program_has_outputs_is_refused() {
    let mut values = fitting();
    values.push(EngineValue::Real(1.0));
    let expected = Misfit::TooMany {
        last: Some("yTime".into()),
        given: 4,
        declared: 3,
    };
    assert_eq!(read_all(&ports(), FAULT, &values), Err(expected));
}

#[test]
fn a_value_of_another_type_than_at_load_names_its_output_and_what_came() {
    let state = EngineValue::Enum {
        class: EnumClassId::SIMPLE_CONTROLLER,
        ordinal: 1,
    };
    let cases = [
        (0, EngineValue::Real(1.0)),
        (0, EngineValue::Integer(1)),
        (1, EngineValue::Boolean(true)),
        (1, EngineValue::Integer(2)),
        (2, EngineValue::String("on".into())),
        (2, state),
    ];
    for (slot, value) in cases {
        let port = &ports()[slot];
        let expected = Misfit::OtherType {
            output: Arc::clone(&port.name),
            came: value.value_type(),
            declared: port.kind,
        };
        let mut values = fitting();
        values[slot] = value;
        assert_eq!(read_all(&ports(), FAULT, &values), Err(expected), "{slot}");
    }
}

#[test]
fn the_count_is_checked_before_the_types() {
    // Too few, and the first of them of another type.
    let values = [EngineValue::Real(1.0), EngineValue::Real(2.0)];
    assert!(matches!(
        read_all(&ports(), FAULT, &values),
        Err(Misfit::TooFew { given: 2, .. })
    ));
}

#[test]
fn a_slot_that_the_engine_counts_and_has_no_value_for_is_refused() {
    let values = fitting();
    let short = |slot: usize| values.get(slot).filter(|_| slot < 2);
    let expected = Misfit::TooFew {
        missing: "yTime".into(),
        given: 2,
        declared: 3,
    };
    assert_eq!(read(&ports(), FAULT, 3, short), Err(expected));
}

#[test]
fn a_fault_output_that_is_not_among_the_outputs_or_not_on_or_off_is_refused() {
    // Load refuses both: this is a program that the host recorded wrongly.
    assert_eq!(read_all(&ports(), 3, &fitting()), Err(Misfit::NoFault));
    assert_eq!(read_all(&ports(), 1, &fitting()), Err(Misfit::NoFault));
    assert_eq!(read_all(&[], 0, &[]), Err(Misfit::NoFault));
}

#[test]
fn each_refusal_says_which_output_did_not_fit_and_what_came() {
    let cases = [
        (
            Misfit::TooFew {
                missing: "yTime".into(),
                given: 2,
                declared: 3,
            },
            "2 values came for its 3 outputs, and none for yTime",
        ),
        (
            Misfit::TooFew {
                missing: "yFault".into(),
                given: 0,
                declared: 1,
            },
            "0 values came for its 1 output, and none for yFault",
        ),
        (
            Misfit::TooMany {
                last: Some("yTime".into()),
                given: 4,
                declared: 3,
            },
            "4 values came for its 3 outputs, the last of them yTime",
        ),
        (
            Misfit::TooMany {
                last: None,
                given: 1,
                declared: 0,
            },
            "1 value came, and it has no output",
        ),
        (
            Misfit::OtherType {
                output: "yRatio".into(),
                came: ValueType::Boolean,
                declared: Kind::Number,
            },
            "yRatio came as on or off, and it was a number at load",
        ),
        (
            Misfit::OtherType {
                output: "yFault".into(),
                came: ValueType::Real,
                declared: Kind::Boolean,
            },
            "yFault came as a number, and it was on or off at load",
        ),
        (Misfit::NoFault, "no yFault came that is on or off"),
    ];
    for (misfit, text) in cases {
        let expected = format!("its answer does not fit the program: {text}");
        assert_eq!(misfit.to_string(), expected);
    }
}

#[test]
fn every_type_that_can_come_and_every_kind_at_load_has_its_own_word_in_the_refusal() {
    let came = [
        (ValueType::Real, "a number"),
        (ValueType::Integer, "an integer"),
        (ValueType::Boolean, "on or off"),
        (ValueType::String, "text"),
        (
            ValueType::Enum(EnumClassId::SIMPLE_CONTROLLER),
            "one of several states",
        ),
    ];
    let at_load = [
        (Kind::Number, "a number"),
        (Kind::Boolean, "on or off"),
        (Kind::Multistate, "one of several states"),
        (Kind::Text, "text"),
    ];
    for (came, came_as) in came {
        for (declared, was) in at_load {
            let misfit = Misfit::OtherType {
                output: "yOut".into(),
                came,
                declared,
            };
            let expected = format!(
                "its answer does not fit the program: yOut came as {came_as}, and it was {was} at load"
            );
            assert_eq!(misfit.to_string(), expected);
        }
    }
}

fn any_value() -> impl Strategy<Value = EngineValue> {
    prop_oneof![
        any::<f64>().prop_map(EngineValue::Real),
        any::<i64>().prop_map(EngineValue::Integer),
        any::<bool>().prop_map(EngineValue::Boolean),
        Just(EngineValue::String("text".into())),
    ]
}

fn any_kind() -> impl Strategy<Value = Kind> {
    prop_oneof![Just(Kind::Number), Just(Kind::Boolean)]
}

/// Whether `value` is of the type that an output of `kind` has.
fn is_of(value: &EngineValue, kind: Kind) -> bool {
    matches!(
        (value, kind),
        (EngineValue::Real(_), Kind::Number) | (EngineValue::Boolean(_), Kind::Boolean)
    )
}

proptest! {
    #[test]
    fn no_answer_is_ever_read_in_part(
        kinds in prop::collection::vec(any_kind(), 0..5),
        values in prop::collection::vec(any_value(), 0..6),
        fault in 0_usize..6,
    ) {
        let ports: Vec<Port> = kinds
            .iter()
            .enumerate()
            .map(|(slot, kind)| port(&format!("y{slot}"), *kind))
            .collect();
        let fits = values.len() == ports.len()
            && values.iter().zip(&ports).all(|(value, port)| is_of(value, port.kind))
            && ports.get(fault).is_some_and(|port| port.kind == Kind::Boolean);
        match read_all(&ports, fault, &values) {
            Ok(read) => {
                prop_assert!(fits);
                prop_assert_eq!(read.outputs.len(), ports.len());
                for ((output, port), value) in read.outputs.iter().zip(&ports).zip(&values) {
                    prop_assert_eq!(&output.name, &port.name);
                    let same = match (&output.value, value) {
                        (Value::Number(read), EngineValue::Real(given)) => {
                            read.to_bits() == given.to_bits()
                        }
                        (Value::Boolean(read), EngineValue::Boolean(given)) => read == given,
                        _ => false,
                    };
                    prop_assert!(same);
                }
                prop_assert!(matches!(values[fault], EngineValue::Boolean(on) if on == read.fault));
            }
            Err(_) => prop_assert!(!fits),
        }
    }
}
