//! How numbers in one unit become numbers in another.
//!
//! A point keeps its numbers in its own unit, and a program may take them in another one. The listed pairs go
//! from the units of points to those that programs take, one way each: nothing converts back yet.
//!
//! - **A pair that is not listed has no conversion.** Its numbers are refused and never passed through.
//! - **A reading and a difference never convert into each other.** 2 °F is 256.48 K as a reading and 1.11 K as
//!   a difference, so the one in the place of the other is wrong by more than 200 degrees.
//! - **Each conversion is the arithmetic that stands here, in this order, in `f64`.** Nothing is merged into one
//!   step, and a division stays one: `x / 100.0` rounds once, where `x * 0.01` rounds twice and can end in
//!   another last digit. A pair that the engine's own table of units has too gives the same bits as the engine,
//!   which a test in `kelva-runtime` holds.
//!
//! Each constant is the `f64` nearest to the exact value, by these definitions: an inch is 0.0254 m and a foot
//! 12 of them, a pound is 0.45359237 kg, standard gravity is 9.80665 m/s², a US gallon is 231 cubic inches, a
//! British thermal unit of the steam tables is 1055.05585262 J, and a ton of refrigeration is 12,000 of them in
//! an hour.

use std::fmt;

use super::unit::{PointUnit, Scale, Unit};

/// The way from numbers in one unit to numbers in another.
///
/// It is looked up once, by [`between`](Self::between), and can then be [applied](Self::apply) to any number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conversion {
    from: PointUnit,
    to: PointUnit,
    operation: Operation,
}

impl Conversion {
    /// The conversion of numbers in `from` into numbers in `to`. That of a unit into itself changes nothing.
    ///
    /// # Errors
    ///
    /// When one is a reading and the other a difference, which is told first, or when the pair is not listed.
    pub fn between(from: PointUnit, to: PointUnit) -> Result<Self, NoConversion> {
        if from.scale != to.scale {
            return Err(NoConversion::OtherScale { from, to });
        }
        let operation = if from.unit == to.unit {
            Operation::Nothing
        } else {
            let operation = Operation::for_pair(from.unit, to.unit, from.scale);
            operation.ok_or(NoConversion::NotListed { from, to })?
        };
        Ok(Self {
            from,
            to,
            operation,
        })
    }

    /// The number that `number` is in the other unit.
    ///
    /// NaN and the infinities come back as they are, to the last bit. Whoever asks refuses them: this decides
    /// nothing about a value that is missing.
    ///
    /// # Errors
    ///
    /// When `number` is finite and the result is not.
    pub fn apply(self, number: f64) -> Result<f64, TooLarge> {
        if !number.is_finite() {
            return Ok(number);
        }
        let converted = self.operation.of(number);
        if converted.is_finite() {
            Ok(converted)
        } else {
            let Self { from, to, .. } = self;
            Err(TooLarge { number, from, to })
        }
    }
}

/// The arithmetic of a conversion.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Operation {
    /// The number stays as it is, to the last bit.
    Nothing,
    Add(f64),
    Subtract(f64),
    Multiply(f64),
    Divide(f64),
    FahrenheitToCelsius,
    FahrenheitToKelvin,
}

/// 0 °C in kelvins.
const FREEZING_IN_KELVINS: f64 = 273.15;

/// A difference of one degree Fahrenheit, in kelvins or in degrees Celsius. It is rounded before it is used, so
/// `x * (5.0 / 9.0)` is not `x * 5.0 / 9.0`.
const KELVINS_PER_DEGREE_FAHRENHEIT: f64 = 5.0 / 9.0;

impl Operation {
    /// The list: the arithmetic from `from` to `to`, both with numbers of `scale`, or `None` for a pair that has none.
    ///
    /// Only for a temperature does the scale make a difference.
    const fn for_pair(from: Unit, to: Unit, scale: Scale) -> Option<Self> {
        use Scale::{Absolute, Difference};
        use Unit::{
            BtuPerHour, CubicFeetPerMinute, CubicMetresPerHour, CubicMetresPerSecond,
            DegreesCelsius, DegreesFahrenheit, FeetPerMinute, GallonsPerMinute, InchesOfWater,
            Kelvins, Kilopascals, Kilowatts, LitresPerSecond, MetresPerSecond, Pascals, Percent,
            PoundsPerSquareInch, TonsOfRefrigeration, Unitless, Watts,
        };
        Some(match (from, to, scale) {
            (DegreesFahrenheit, Kelvins, Absolute) => Self::FahrenheitToKelvin,
            (DegreesCelsius, Kelvins, Absolute) => Self::Add(FREEZING_IN_KELVINS),
            (DegreesFahrenheit, DegreesCelsius, Absolute) => Self::FahrenheitToCelsius,
            (Kelvins, DegreesCelsius, Absolute) => Self::Subtract(FREEZING_IN_KELVINS),
            (DegreesFahrenheit, Kelvins | DegreesCelsius, Difference) => {
                Self::Multiply(KELVINS_PER_DEGREE_FAHRENHEIT)
            }
            (DegreesCelsius, Kelvins, Difference) | (Kelvins, DegreesCelsius, Difference) => {
                Self::Nothing
            }

            (Kilopascals, Pascals, _) => Self::Multiply(1000.0),
            (PoundsPerSquareInch, Pascals, _) => Self::Multiply(6894.757293168362),
            (InchesOfWater, Pascals, _) => Self::Multiply(249.08891),
            (Pascals, Kilopascals, _) => Self::Divide(1000.0),
            (PoundsPerSquareInch, Kilopascals, _) => Self::Multiply(6.894757293168361),
            (InchesOfWater, Kilopascals, _) => Self::Multiply(0.24908891),

            (LitresPerSecond, CubicMetresPerSecond, _) => Self::Divide(1000.0),
            (CubicFeetPerMinute, CubicMetresPerSecond, _) => Self::Multiply(0.0004719474432),
            (GallonsPerMinute, CubicMetresPerSecond, _) => Self::Multiply(0.0000630901964),
            (CubicMetresPerHour, CubicMetresPerSecond, _) => Self::Divide(3600.0),
            (CubicMetresPerSecond, LitresPerSecond, _) => Self::Multiply(1000.0),
            (CubicFeetPerMinute, LitresPerSecond, _) => Self::Multiply(0.4719474432),
            (GallonsPerMinute, LitresPerSecond, _) => Self::Multiply(0.0630901964),
            (CubicMetresPerHour, LitresPerSecond, _) => Self::Divide(3.6),

            (FeetPerMinute, MetresPerSecond, _) => Self::Multiply(0.00508),

            (Kilowatts, Watts, _) => Self::Multiply(1000.0),
            (BtuPerHour, Watts, _) => Self::Multiply(0.2930710701722222),
            (TonsOfRefrigeration, Watts, _) => Self::Multiply(3516.8528420666667),
            (Watts, Kilowatts, _) => Self::Divide(1000.0),
            (BtuPerHour, Kilowatts, _) => Self::Multiply(0.0002930710701722222),
            (TonsOfRefrigeration, Kilowatts, _) => Self::Multiply(3.5168528420666667),
            (Kilowatts, TonsOfRefrigeration, _) => Self::Divide(3.5168528420666667),
            (BtuPerHour, TonsOfRefrigeration, _) => Self::Divide(12000.0),

            // From parts of a million to one there is none on purpose. A program that takes a carbon dioxide
            // number of 800 can call its unit one as well, and would get 0.0008.
            (Percent, Unitless, _) => Self::Divide(100.0),
            (Unitless, Percent, _) => Self::Multiply(100.0),

            _ => return None,
        })
    }

    /// The result for a finite `x`.
    fn of(self, x: f64) -> f64 {
        match self {
            Self::Nothing => x,
            Self::Add(more) => x + more,
            Self::Subtract(less) => x - less,
            Self::Multiply(factor) => x * factor,
            Self::Divide(divisor) => x / divisor,
            Self::FahrenheitToCelsius => (x - 32.0) * KELVINS_PER_DEGREE_FAHRENHEIT,
            Self::FahrenheitToKelvin => {
                (x - 32.0) * KELVINS_PER_DEGREE_FAHRENHEIT + FREEZING_IN_KELVINS
            }
        }
    }
}

/// Why numbers in one unit do not convert into numbers in another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoConversion {
    /// One is a reading and the other a difference, whatever the units are.
    OtherScale {
        /// What the numbers are in.
        from: PointUnit,
        /// What they were to be in.
        to: PointUnit,
    },
    /// The scale is the same, and no conversion is listed from the one unit to the other.
    NotListed {
        /// What the numbers are in.
        from: PointUnit,
        /// What they were to be in.
        to: PointUnit,
    },
}

impl fmt::Display for NoConversion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::OtherScale { from, to } | Self::NotListed { from, to }) = *self;
        let [from, to] = [from, to].map(Named);
        let why = match self {
            Self::OtherScale { .. } => "a reading and a difference never convert into each other",
            Self::NotListed { .. } => "no such conversion is listed",
        };
        write!(f, "{from} does not convert into {to}: {why}")
    }
}

impl std::error::Error for NoConversion {}

/// A finite number that is too large to be written in the other unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooLarge {
    /// The number, in `from`.
    pub number: f64,
    /// What it is in.
    pub from: PointUnit,
    /// What it was to be in.
    pub to: PointUnit,
}

impl fmt::Display for TooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { number, from, to } = *self;
        let [from, to] = [from, to].map(Named);
        // In full, such a number has more than 300 digits.
        write!(f, "{number:e} in {from} is too large for a number in {to}")
    }
}

impl std::error::Error for TooLarge {}

/// A unit in the text of an error, with its scale.
struct Named(PointUnit);

impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let PointUnit { unit, scale } = self.0;
        write!(f, "{} ({})", unit.code(), scale.code())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::collections::BTreeSet;

    use super::Scale::{Absolute, Difference};
    use super::*;

    /// A unit, another one, a number in the first, and what it is in the second.
    type Worked = (&'static str, &'static str, f64, f64);

    /// Two numbers of each of the 29 pairs, as readings. The temperatures come first.
    ///
    /// Each result was worked out outside of this program, with exact fractions from the definitions at the top
    /// of this file, and is the `f64` nearest to the exact one. For each pair one of the two numbers ends in
    /// another last digit when a division is written as a multiplication, a constant is off by its last digit,
    /// or the steps are taken in another order, wherever there is such a number.
    ///
    /// The numbers from `K` to `DEG_C` are far from those of a building on purpose: near them the subtraction
    /// shows that 273.15 is rounded, and the result is not the nearest one. That arithmetic is the engine's.
    const READINGS: [Worked; 58] = [
        ("DEG_F", "K", 55.4, 286.15),
        ("DEG_F", "K", 150.5, 338.98333333333335),
        ("DEG_C", "K", 21.5, 294.65),
        ("DEG_C", "K", -17.2, 255.95),
        ("DEG_F", "DEG_C", -40.0, -40.0),
        ("DEG_F", "DEG_C", 55.6, 13.111111111111112),
        ("K", "DEG_C", 127.7, -145.45),
        ("K", "DEG_C", 529.2, 256.05000000000007),
        ("KiloPA", "PA", 101.3, 101300.0),
        ("KiloPA", "PA", 1.9, 1900.0),
        ("PSI", "PA", 14.7, 101352.93220957491),
        ("PSI", "PA", 30.0, 206842.71879505084),
        ("IN_H2O", "PA", 1.5, 373.633365),
        ("IN_H2O", "PA", 1.9, 473.26892899999996),
        ("PA", "KiloPA", 249.1, 0.2491),
        ("PA", "KiloPA", 25.5, 0.0255),
        ("PSI", "KiloPA", 14.7, 101.3529322095749),
        ("PSI", "KiloPA", 17.0, 117.21087398386214),
        ("IN_H2O", "KiloPA", 1.5, 0.373633365),
        ("IN_H2O", "KiloPA", 3.7, 0.9216289670000001),
        ("L-PER-SEC", "M3-PER-SEC", 300.0, 0.3),
        ("L-PER-SEC", "M3-PER-SEC", 472.5, 0.4725),
        ("FT3-PER-MIN", "M3-PER-SEC", 1200.0, 0.56633693184),
        ("FT3-PER-MIN", "M3-PER-SEC", 1059.2, 0.49988673183744003),
        ("GAL_US-PER-MIN", "M3-PER-SEC", 120.0, 0.007570823568),
        ("GAL_US-PER-MIN", "M3-PER-SEC", 35.5, 0.0022397019722),
        ("M3-PER-HR", "M3-PER-SEC", 1700.0, 0.4722222222222222),
        ("M3-PER-HR", "M3-PER-SEC", 1700.7, 0.4724166666666667),
        ("M3-PER-SEC", "L-PER-SEC", 0.57, 570.0),
        ("M3-PER-SEC", "L-PER-SEC", 0.95, 950.0),
        ("FT3-PER-MIN", "L-PER-SEC", 1200.0, 566.33693184),
        ("FT3-PER-MIN", "L-PER-SEC", 1084.7, 511.92139163904),
        ("GAL_US-PER-MIN", "L-PER-SEC", 35.8, 2.25862903112),
        ("GAL_US-PER-MIN", "L-PER-SEC", 38.8, 2.44789962032),
        ("M3-PER-HR", "L-PER-SEC", 1700.0, 472.22222222222223),
        ("M3-PER-HR", "L-PER-SEC", 1699.8, 472.16666666666663),
        ("FT-PER-MIN", "M-PER-SEC", 500.0, 2.54),
        ("FT-PER-MIN", "M-PER-SEC", 505.6, 2.568448),
        ("KiloW", "W", 12.6, 12600.0),
        ("KiloW", "W", 14.7, 14700.0),
        ("BTU_IT-PER-HR", "W", 24000.0, 7033.705684133333),
        ("BTU_IT-PER-HR", "W", 24000.2, 7033.764298347368),
        ("TON_FG", "W", 2.5, 8792.132105166667),
        ("TON_FG", "W", 1.9, 6682.020399926666),
        ("W", "KiloW", 746.3, 0.7463),
        ("W", "KiloW", 746.8, 0.7467999999999999),
        ("BTU_IT-PER-HR", "KiloW", 24000.2, 7.033764298347368),
        ("BTU_IT-PER-HR", "KiloW", 24000.3, 7.033793605454385),
        ("TON_FG", "KiloW", 2.5, 8.792132105166667),
        ("TON_FG", "KiloW", 4.3, 15.122467220886666),
        ("KiloW", "TON_FG", 12.6, 3.582748714784339),
        ("KiloW", "TON_FG", 12.8, 3.6396177420031384),
        ("BTU_IT-PER-HR", "TON_FG", 24000.0, 2.0),
        ("BTU_IT-PER-HR", "TON_FG", 23999.1, 1.999925),
        ("PERCENT", "UNITLESS", 42.7, 0.42700000000000005),
        ("PERCENT", "UNITLESS", 43.1, 0.431),
        ("UNITLESS", "PERCENT", 0.07, 7.000000000000001),
        ("UNITLESS", "PERCENT", 0.47, 47.0),
    ];

    /// The same for the temperatures as differences.
    const DIFFERENCES: [Worked; 8] = [
        ("DEG_F", "K", 2.0, 1.1111111111111112),
        ("DEG_F", "K", 56.2, 31.222222222222225),
        ("DEG_C", "K", 2.5, 2.5),
        ("DEG_C", "K", -0.1, -0.1),
        ("DEG_F", "DEG_C", 18.0, 10.0),
        ("DEG_F", "DEG_C", 56.2, 31.222222222222225),
        ("K", "DEG_C", 2.5, 2.5),
        ("K", "DEG_C", -0.1, -0.1),
    ];

    fn unit(name: &str, scale: Scale) -> PointUnit {
        let unit = Unit::from_code(name).unwrap();
        PointUnit { unit, scale }
    }

    fn between(from: &str, to: &str, scale: Scale) -> Conversion {
        Conversion::between(unit(from, scale), unit(to, scale)).unwrap()
    }

    /// The pairs that are listed, by their names, each at both scales.
    fn listed() -> Vec<(&'static str, &'static str, Scale)> {
        let pairs: BTreeSet<_> = READINGS.iter().map(|&(from, to, ..)| (from, to)).collect();
        assert_eq!(pairs.len(), 29);
        let of = |(from, to)| [Absolute, Difference].map(|scale| (from, to, scale));
        pairs.into_iter().flat_map(of).collect()
    }

    /// Every unit but those of a temperature converts as a difference like a reading.
    #[test]
    fn each_listed_pair_gives_the_numbers_that_were_worked_out_by_hand_at_both_scales() {
        let (_, of_other_units) = READINGS.split_at(DIFFERENCES.len());
        for (scale, worked) in [
            (Absolute, READINGS.as_slice()),
            (Difference, &DIFFERENCES),
            (Difference, of_other_units),
        ] {
            for &(from, to, number, expected) in worked {
                let found = between(from, to, scale).apply(number).unwrap();
                let at = format!("{number} {from} to {to}, {scale:?}: {found} for {expected}");
                assert_eq!(found.to_bits(), expected.to_bits(), "{at}");
            }
        }
    }

    #[test]
    fn a_pair_that_is_not_listed_is_refused_at_each_scale_and_every_unit_converts_into_itself() {
        let listed = listed();
        let mut refused = 0;
        for scale in [Absolute, Difference] {
            for from in Unit::ALL.iter().map(|unit| unit.code()) {
                for to in Unit::ALL.iter().map(|unit| unit.code()) {
                    let [of, into] = [from, to].map(|name| unit(name, scale));
                    let found = Conversion::between(of, into);
                    if from == to || listed.contains(&(from, to, scale)) {
                        assert!(found.is_ok(), "{from} to {to}, {scale:?}");
                    } else {
                        let expected = NoConversion::NotListed { from: of, to: into };
                        assert_eq!(found, Err(expected));
                        refused += 1;
                    }
                }
            }
        }
        assert_eq!(refused, 2 * (25 * 25 - 25 - 29));
    }

    #[test]
    fn parts_of_a_million_are_no_fraction_of_one() {
        let refused = Conversion::between(unit("PPM", Absolute), unit("UNITLESS", Absolute));
        let text = refused.unwrap_err().to_string();
        let expected = "PPM (absolute) does not convert into UNITLESS (absolute): no such conversion is listed";
        assert_eq!(text, expected);
    }

    #[test]
    fn a_listed_pair_joins_two_units_of_one_quantity_kind() {
        for (from, to, scale) in listed() {
            let [from, to] = [from, to].map(|name| unit(name, scale).unit.quantity_kind());
            assert_eq!(from, to);
        }
    }

    #[test]
    fn two_degrees_fahrenheit_are_another_thing_as_a_reading_than_as_a_difference() {
        let kelvins = |scale| between("DEG_F", "K", scale).apply(2.0).unwrap();
        assert_eq!(kelvins(Absolute), 256.4833333333333);
        assert_eq!(kelvins(Difference), 1.1111111111111112);
    }

    /// Also for one unit on both sides, and also where the pair is not listed: another scale is told first.
    #[test]
    fn a_reading_and_a_difference_never_convert_into_each_other_whatever_the_units_are() {
        for &one in Unit::ALL {
            for &other in Unit::ALL {
                for (before, after) in [(Absolute, Difference), (Difference, Absolute)] {
                    let from = PointUnit {
                        unit: one,
                        scale: before,
                    };
                    let to = PointUnit {
                        unit: other,
                        scale: after,
                    };
                    let expected = Err(NoConversion::OtherScale { from, to });
                    assert_eq!(Conversion::between(from, to), expected);
                }
            }
        }
        let fahrenheit = [Absolute, Difference].map(|scale| unit("DEG_F", scale));
        let refused = Conversion::between(fahrenheit[0], fahrenheit[1]).unwrap_err();
        let expected = "DEG_F (absolute) does not convert into DEG_F (difference): \
                        a reading and a difference never convert into each other";
        assert_eq!(refused.to_string(), expected);
    }

    #[test]
    fn what_is_no_finite_number_comes_back_to_the_last_bit() {
        let numbers = [
            f64::NAN.to_bits(),
            // A sign and a payload, and one that signals.
            0xFFF8_0000_0000_1234,
            0x7FF0_0000_0000_0001,
            0xFFF4_5678_9ABC_DEF0,
            f64::INFINITY.to_bits(),
            f64::NEG_INFINITY.to_bits(),
        ];
        let itself = Unit::ALL
            .iter()
            .map(|unit| (unit.code(), unit.code(), Absolute));
        for (from, to, scale) in listed().into_iter().chain(itself) {
            for bits in numbers {
                let found = between(from, to, scale)
                    .apply(f64::from_bits(bits))
                    .unwrap();
                assert_eq!(found.to_bits(), bits, "{bits:x} {from} to {to}, {scale:?}");
            }
        }
    }

    #[test]
    fn a_unit_into_itself_changes_no_bit_of_a_finite_number() {
        let smallest = f64::from_bits(1);
        for number in [0.0, -0.0, smallest, -smallest, f64::MAX, f64::MIN, 0.1] {
            for &unit in Unit::ALL {
                for scale in [Absolute, Difference] {
                    let found = between(unit.code(), unit.code(), scale).apply(number);
                    assert_eq!(found.unwrap().to_bits(), number.to_bits(), "{number:e}");
                }
            }
        }
    }

    /// The zero with a sign keeps it where nothing is added, and the smallest number is no reason to refuse.
    #[test]
    fn the_numbers_next_to_zero_convert_like_any_other() {
        let smallest = f64::from_bits(1);
        for (from, to, number, expected) in [
            ("PERCENT", "UNITLESS", -0.0, -0.0),
            ("PERCENT", "UNITLESS", smallest, 0.0),
            ("UNITLESS", "PERCENT", smallest, f64::from_bits(100)),
            ("DEG_C", "K", -0.0, 273.15),
            ("DEG_F", "DEG_C", -0.0, -17.77777777777778),
        ] {
            let found = between(from, to, Absolute).apply(number).unwrap();
            assert_eq!(
                found.to_bits(),
                expected.to_bits(),
                "{number:e} {from} to {to}"
            );
        }
    }

    /// Each pair whose numbers grow, with the largest one that still fits. The exact factors give the same ones, but for
    /// `TON_FG` to `KiloW`: there the next number would just fit, and the rounded factor makes it too large.
    #[test]
    fn a_finite_number_that_does_not_fit_in_the_other_unit_is_refused_and_the_one_before_it_is_not()
    {
        for (from, to, largest) in [
            ("KiloPA", "PA", 1.7976931348623156e305),
            ("PSI", "PA", 2.6073334541355814e304),
            ("IN_H2O", "PA", 7.217074155819765e305),
            ("PSI", "KiloPA", 2.6073334541355817e307),
            ("M3-PER-SEC", "L-PER-SEC", 1.7976931348623156e305),
            ("KiloW", "W", 1.7976931348623156e305),
            ("TON_FG", "W", 5.111652990876659e304),
            ("TON_FG", "KiloW", 5.111652990876659e307),
            ("UNITLESS", "PERCENT", 1.7976931348623156e306),
        ] {
            let conversion = between(from, to, Absolute);
            for sign in [1.0, -1.0] {
                let fits = conversion.apply(sign * largest).unwrap();
                assert!(fits.is_finite() && fits.signum() == sign, "{from} to {to}");
                let number = sign * largest.next_up();
                let [from, to] = [from, to].map(|name| unit(name, Absolute));
                let refused = TooLarge { number, from, to };
                assert_eq!(conversion.apply(number), Err(refused));
            }
        }
        let text = between("KiloPA", "PA", Difference).apply(-1e306);
        let expected = "-1e306 in KiloPA (difference) is too large for a number in PA (difference)";
        assert_eq!(text.unwrap_err().to_string(), expected);
    }

    #[test]
    fn no_finite_temperature_is_too_large() {
        for (from, to, ..) in &READINGS[..DIFFERENCES.len()] {
            for scale in [Absolute, Difference] {
                for number in [f64::MAX, f64::MIN] {
                    let found = between(from, to, scale).apply(number).unwrap();
                    assert!(found.is_finite() && found.signum() == number.signum());
                }
            }
        }
    }
}
