//! The node's conversions beside the engine's own table of units.
//!
//! The engine converts a recorded trend by its table, `oce_verify::convert_unit`, when a program is checked against a
//! device. The node converts a reading by [`Conversion`]. So that the two never disagree, not in the last digit either, a
//! pair that both have gives the same bits.

use kelva_points::point::{Conversion, PointUnit, Scale, Unit};
use oce_verify::{UnitError, convert_unit};
use proptest::prelude::*;

use Scale::{Absolute, Difference};

/// Twelve of the engine's thirteen rows, in its order: its spellings of a pair, and the node's units for them.
///
/// The one left out is `inH2O_60F` to `Pa`, the inch of water at 60 °F. No BACnet device can name it.
const SHARED: [([&str; 2], [&str; 2], Scale); 12] = [
    (["degF", "K"], ["DEG_F", "K"], Absolute),
    (["degC", "K"], ["DEG_C", "K"], Absolute),
    (["degF", "degC"], ["DEG_F", "DEG_C"], Absolute),
    (["K", "degC"], ["K", "DEG_C"], Absolute),
    (["degF_delta", "K"], ["DEG_F", "K"], Difference),
    (["degC_delta", "K"], ["DEG_C", "K"], Difference),
    (["kPa", "Pa"], ["KiloPA", "PA"], Absolute),
    (["inH2O", "Pa"], ["IN_H2O", "PA"], Absolute),
    (["cfm", "m3/s"], ["FT3-PER-MIN", "M3-PER-SEC"], Absolute),
    (["L/s", "m3/s"], ["L-PER-SEC", "M3-PER-SEC"], Absolute),
    (["percent", "1"], ["PERCENT", "UNITLESS"], Absolute),
    (["%", "1"], ["PERCENT", "UNITLESS"], Absolute),
];

/// The bits of what the node makes of `number`, or `None` when that is too large.
fn ours([from, to]: [&str; 2], scale: Scale, number: f64) -> Option<u64> {
    let [from, to] = [from, to].map(|name| PointUnit {
        unit: Unit::from_code(name).unwrap(),
        scale,
    });
    let conversion = Conversion::between(from, to).unwrap();
    conversion.apply(number).ok().map(f64::to_bits)
}

/// The same of the engine, which refuses a number in a listed pair for nothing else.
fn the_engines([from, to]: [&str; 2], number: f64) -> Option<u64> {
    match convert_unit(from, to, number) {
        Ok(converted) => Some(converted.to_bits()),
        Err(UnitError::Overflow { .. }) => None,
        Err(other) => panic!("{other}"),
    }
}

fn assert_same_bits(number: f64) {
    for (spelled, units, scale) in SHARED {
        let (ours, engines) = (ours(units, scale, number), the_engines(spelled, number));
        assert_eq!(ours, engines, "{number:e} from {spelled:?}");
    }
}

#[test]
fn a_pair_that_the_engine_has_too_gives_the_same_bits_at_the_ends_and_for_what_is_no_number() {
    // The largest that still fits in pascals, from kilopascals and from inches of water.
    let (kilopascals, inches) = (1.7976931348623156e305, 7.217074155819765e305);
    for number in [
        0.0,
        f64::from_bits(1),
        f64::MIN_POSITIVE,
        32.0,
        55.4,
        273.15,
        459.67,
        kilopascals,
        kilopascals.next_up(),
        inches,
        inches.next_up(),
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
        // One with a payload, and one that signals.
        f64::from_bits(0x7FF8_0000_0000_1234),
        f64::from_bits(0x7FF0_0000_0000_0001),
    ] {
        assert_same_bits(number);
        assert_same_bits(-number);
    }
    // Here both refuse.
    let too_large = kilopascals.next_up();
    assert_eq!(ours(["KiloPA", "PA"], Absolute, too_large), None);
    assert_eq!(the_engines(["kPa", "Pa"], too_large), None);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 4_096,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn a_pair_that_the_engine_has_too_gives_the_same_bits_for_any_number(
        number in prop_oneof![
            any::<u64>().prop_map(f64::from_bits),
            -2_000.0..2_000.0,
            (-100_000..100_000_i32).prop_map(|tenths| f64::from(tenths) / 10.0),
        ],
    ) {
        assert_same_bits(number);
    }
}

/// An engine that lists one more of these pairs turns this red. The pair then belongs into [`SHARED`].
#[test]
fn the_engine_has_no_other_pair_of_the_units_that_both_have() {
    let mut spellings: Vec<_> = SHARED.iter().flat_map(|row| row.0).collect();
    spellings.sort_unstable();
    spellings.dedup();
    assert_eq!(spellings.len(), 14);
    for &from in &spellings {
        for &to in spellings.iter().filter(|to| **to != from) {
            let is_shared = SHARED.iter().any(|row| row.0 == [from, to]);
            let found = convert_unit(from, to, 1.0);
            assert_eq!(found.is_ok(), is_shared, "{from} to {to}");
        }
    }
    // The row that is left out is another inch than the one that the node has.
    assert_eq!(convert_unit("inH2O_60F", "Pa", 1.0), Ok(248.84));
    let inch = ours(["IN_H2O", "PA"], Absolute, 1.0);
    assert_eq!(inch, Some(249.08891_f64.to_bits()));
}
