//! The register of units: the one list of units in the node.
//!
//! Each unit has one entry: its name, its quantity kind and the codes by which a device names it. The scale is
//! no part of an entry. It stands beside the unit in a [`PointUnit`], because one name serves readings and
//! differences alike.
//!
//! The names are the local names of QUDT 3.3.0, the vocabulary of the site model. The codes are the numbers
//! that BACnet gives its engineering units. A piece that needs another unit adds it here, with its entry.

/// What a point's numbers are in: a unit, and whether they are readings or differences.
///
/// The two belong together. 10 degrees Celsius is 50 degrees Fahrenheit as a temperature and 18 as a
/// difference between two temperatures, and no unit says by itself which of them is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PointUnit {
    /// The unit.
    pub unit: Unit,
    /// Whether the numbers are readings on the unit's scale or differences between two of them.
    pub scale: Scale,
}

impl PointUnit {
    /// Whether a device that names the unit of a number by this BACnet code gives it in this unit.
    ///
    /// The unit's plain code always does, at a difference too: devices use it for setpoint adjustments. A
    /// further code does where its entry says so. A code of a difference does only at a point that is one,
    /// because the scale comes from the point and never from the code.
    ///
    /// It is for what a device says. What the node sends has the [plain code](Unit::plain_bacnet_code).
    pub(crate) const fn is_named_by_bacnet(self, code: u32) -> bool {
        let entry = self.unit.entry();
        let is_further = match (entry.further, self.scale) {
            (Some(Further::AtAnyPoint(further)), _)
            | (Some(Further::AtADifference(further)), Scale::Difference) => code == further,
            (Some(Further::AtADifference(_)), Scale::Absolute) | (None, _) => false,
        };
        code == entry.plain || is_further
    }
}

/// Whether a number is a reading on its unit's scale or a difference between two readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scale {
    /// A reading, such as a supply air temperature. Use it too where the two convert alike, as for a
    /// flow.
    Absolute,
    /// A difference between two readings, such as how much a coil cools the air.
    Difference,
}

impl Scale {
    /// Its one spelling in a table of the store.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Absolute => "absolute",
            Self::Difference => "difference",
        }
    }

    /// The scale that is spelled `code`, or `None` when none is.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        let mut scales = [Self::Absolute, Self::Difference].into_iter();
        scales.find(|scale| scale.code() == code)
    }
}

/// What a unit measures. Only units of one kind convert into each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QuantityKind {
    /// How warm something is, or how much warmer than something else.
    Temperature,
    /// Force on an area, such as the static pressure of a duct.
    Pressure,
    /// How much air or water passes in a time, by its volume.
    VolumeFlowRate,
    /// How fast air or water moves.
    Velocity,
    /// Energy in a time: electric, or heat that is moved.
    Power,
    /// Electric energy or heat.
    Energy,
    /// How much room something takes, such as the water or gas that a meter has counted.
    Volume,
    /// A share of something, or a number that counts nothing else.
    DimensionlessRatio,
}

/// A unit of measure. The list is closed: a unit that is not in it cannot be recorded.
///
/// Gallons and therms are those of the United States.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    /// Degrees Celsius.
    DegreesCelsius,
    /// Degrees Fahrenheit.
    DegreesFahrenheit,
    /// Kelvins.
    Kelvins,
    /// Pascals.
    Pascals,
    /// Kilopascals.
    Kilopascals,
    /// Pounds of force on a square inch.
    PoundsPerSquareInch,
    /// Inches of water, the conventional inch: water of 1,000 kg in a cubic metre.
    InchesOfWater,
    /// Cubic metres in a second.
    CubicMetresPerSecond,
    /// Cubic metres in an hour.
    CubicMetresPerHour,
    /// Litres in a second.
    LitresPerSecond,
    /// Cubic feet in a minute.
    CubicFeetPerMinute,
    /// Gallons in a minute.
    GallonsPerMinute,
    /// Metres in a second.
    MetresPerSecond,
    /// Feet in a minute.
    FeetPerMinute,
    /// Watts.
    Watts,
    /// Kilowatts.
    Kilowatts,
    /// British thermal units in an hour, by the unit of the international steam tables.
    BtuPerHour,
    /// Tons of refrigeration: 12,000 British thermal units in an hour each.
    TonsOfRefrigeration,
    /// Kilowatt-hours.
    KilowattHours,
    /// Therms.
    Therms,
    /// Cubic metres.
    CubicMetres,
    /// Gallons.
    Gallons,
    /// A number whose unit is one, such as a fraction from 0 to 1.
    ///
    /// It says more than a point that declares no unit, which takes any number: here the device has to say
    /// itself that the number has none.
    Unitless,
    /// Parts of a hundred.
    Percent,
    /// Parts of a million. Whether by volume or by mass is the meaning of the point.
    PartsPerMillion,
}

/// A code beside the plain one that a device may give for numbers in a unit. None has more than one.
#[derive(Clone, Copy)]
enum Further {
    /// It says more than the unit, as relative humidity does for percent.
    AtAnyPoint(u32),
    /// It is the unit of a difference, so a reading is never in it.
    AtADifference(u32),
}

/// What the register holds of one unit.
struct Entry {
    /// The local name in QUDT.
    name: &'static str,
    kind: QuantityKind,
    /// The BACnet code that says the unit and nothing else.
    plain: u32,
    further: Option<Further>,
}

impl Entry {
    const fn new(name: &'static str, kind: QuantityKind, plain: u32) -> Self {
        Self {
            name,
            kind,
            plain,
            further: None,
        }
    }

    const fn or(mut self, further: Further) -> Self {
        self.further = Some(further);
        self
    }
}

impl Unit {
    /// Every unit, those of one quantity kind beside each other.
    pub const ALL: &[Self] = &[
        Self::DegreesCelsius,
        Self::DegreesFahrenheit,
        Self::Kelvins,
        Self::Pascals,
        Self::Kilopascals,
        Self::PoundsPerSquareInch,
        Self::InchesOfWater,
        Self::CubicMetresPerSecond,
        Self::CubicMetresPerHour,
        Self::LitresPerSecond,
        Self::CubicFeetPerMinute,
        Self::GallonsPerMinute,
        Self::MetresPerSecond,
        Self::FeetPerMinute,
        Self::Watts,
        Self::Kilowatts,
        Self::BtuPerHour,
        Self::TonsOfRefrigeration,
        Self::KilowattHours,
        Self::Therms,
        Self::CubicMetres,
        Self::Gallons,
        Self::Unitless,
        Self::Percent,
        Self::PartsPerMillion,
    ];

    /// The register. A unit without an entry does not compile.
    const fn entry(self) -> Entry {
        use Further::{AtADifference, AtAnyPoint};
        use QuantityKind as Kind;
        match self {
            Self::DegreesCelsius => {
                Entry::new("DEG_C", Kind::Temperature, 62).or(AtADifference(121))
            }
            Self::DegreesFahrenheit => {
                Entry::new("DEG_F", Kind::Temperature, 64).or(AtADifference(120))
            }
            Self::Kelvins => Entry::new("K", Kind::Temperature, 63).or(AtADifference(121)),
            Self::Pascals => Entry::new("PA", Kind::Pressure, 53),
            Self::Kilopascals => Entry::new("KiloPA", Kind::Pressure, 54),
            Self::PoundsPerSquareInch => Entry::new("PSI", Kind::Pressure, 56),
            Self::InchesOfWater => Entry::new("IN_H2O", Kind::Pressure, 58),
            Self::CubicMetresPerSecond => Entry::new("M3-PER-SEC", Kind::VolumeFlowRate, 85),
            Self::CubicMetresPerHour => Entry::new("M3-PER-HR", Kind::VolumeFlowRate, 135),
            Self::LitresPerSecond => Entry::new("L-PER-SEC", Kind::VolumeFlowRate, 87),
            Self::CubicFeetPerMinute => Entry::new("FT3-PER-MIN", Kind::VolumeFlowRate, 84),
            Self::GallonsPerMinute => Entry::new("GAL_US-PER-MIN", Kind::VolumeFlowRate, 89),
            Self::MetresPerSecond => Entry::new("M-PER-SEC", Kind::Velocity, 74),
            Self::FeetPerMinute => Entry::new("FT-PER-MIN", Kind::Velocity, 77),
            Self::Watts => Entry::new("W", Kind::Power, 47),
            Self::Kilowatts => Entry::new("KiloW", Kind::Power, 48),
            Self::BtuPerHour => Entry::new("BTU_IT-PER-HR", Kind::Power, 50),
            Self::TonsOfRefrigeration => Entry::new("TON_FG", Kind::Power, 52),
            Self::KilowattHours => Entry::new("KiloW-HR", Kind::Energy, 19),
            Self::Therms => Entry::new("THM_US", Kind::Energy, 21),
            Self::CubicMetres => Entry::new("M3", Kind::Volume, 80),
            Self::Gallons => Entry::new("GAL_US", Kind::Volume, 83),
            Self::Unitless => Entry::new("UNITLESS", Kind::DimensionlessRatio, 95),
            Self::Percent => Entry::new("PERCENT", Kind::DimensionlessRatio, 98).or(AtAnyPoint(29)),
            Self::PartsPerMillion => Entry::new("PPM", Kind::DimensionlessRatio, 96),
        }
    }

    /// The unit's name in QUDT, such as `DEG_C`: its one spelling in a file or an answer of the API.
    ///
    /// QUDT has no unit for a difference of temperatures, so the name goes with a [`Scale`].
    #[must_use]
    pub const fn code(self) -> &'static str {
        self.entry().name
    }

    /// The unit that is spelled `code`, or `None` when no unit is.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|unit| unit.code() == code)
    }

    /// What the unit measures.
    #[must_use]
    pub const fn quantity_kind(self) -> QuantityKind {
        self.entry().kind
    }

    /// The BACnet code that says the unit and nothing else. A write goes out with it, and never with a further
    /// one.
    pub(crate) const fn plain_bacnet_code(self) -> u32 {
        self.entry().plain
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use bacnet_types::enums::EngineeringUnits as Codes;
    use kelva_base::settings::{
        self, Changed, Declaration, Figure, Group, SaferDirection, Scope, TakesEffect, ValueType,
    };

    use super::QuantityKind::{
        DimensionlessRatio, Energy, Power, Pressure, Temperature, Velocity, Volume, VolumeFlowRate,
    };
    use super::*;

    /// The first list of the units note, in its order. Each code stands here by the name that the BACnet stack
    /// has for it.
    const LISTED: [(&str, QuantityKind, Codes); 25] = [
        ("DEG_C", Temperature, Codes::DEGREES_CELSIUS),
        ("DEG_F", Temperature, Codes::DEGREES_FAHRENHEIT),
        ("K", Temperature, Codes::KELVIN),
        ("PA", Pressure, Codes::PASCALS),
        ("KiloPA", Pressure, Codes::KILOPASCALS),
        ("PSI", Pressure, Codes::POUNDS_FORCE_PER_SQUARE_INCH),
        ("IN_H2O", Pressure, Codes::INCHES_OF_WATER),
        ("M3-PER-SEC", VolumeFlowRate, Codes::CUBIC_METERS_PER_SECOND),
        ("M3-PER-HR", VolumeFlowRate, Codes::CUBIC_METERS_PER_HOUR),
        ("L-PER-SEC", VolumeFlowRate, Codes::LITERS_PER_SECOND),
        ("FT3-PER-MIN", VolumeFlowRate, Codes::CUBIC_FEET_PER_MINUTE),
        (
            "GAL_US-PER-MIN",
            VolumeFlowRate,
            Codes::US_GALLONS_PER_MINUTE,
        ),
        ("M-PER-SEC", Velocity, Codes::METERS_PER_SECOND),
        ("FT-PER-MIN", Velocity, Codes::FEET_PER_MINUTE),
        ("W", Power, Codes::WATTS),
        ("KiloW", Power, Codes::KILOWATTS),
        ("BTU_IT-PER-HR", Power, Codes::BTUS_PER_HOUR),
        ("TON_FG", Power, Codes::TONS_REFRIGERATION),
        ("KiloW-HR", Energy, Codes::KILOWATT_HOURS),
        ("THM_US", Energy, Codes::THERMS),
        ("M3", Volume, Codes::CUBIC_METERS),
        ("GAL_US", Volume, Codes::US_GALLONS),
        ("UNITLESS", DimensionlessRatio, Codes::NO_UNITS),
        ("PERCENT", DimensionlessRatio, Codes::PERCENT),
        ("PPM", DimensionlessRatio, Codes::PARTS_PER_MILLION),
    ];

    #[test]
    fn each_of_the_25_units_has_its_own_name_kind_and_plain_code() {
        let found = Unit::ALL.iter().map(|unit| {
            let code = Codes::from_raw(unit.plain_bacnet_code());
            (unit.code(), unit.quantity_kind(), code)
        });
        assert!(found.eq(LISTED));
    }

    #[test]
    fn no_name_stands_twice_and_no_code_but_that_of_a_difference_in_celsius_and_in_kelvin() {
        let names: BTreeSet<_> = Unit::ALL.iter().map(|unit| unit.code()).collect();
        assert_eq!(names.len(), 25);
        let mut named_by = BTreeMap::<u32, Vec<&str>>::new();
        for unit in Unit::ALL {
            let further = unit.entry().further.map(|further| match further {
                Further::AtAnyPoint(code) | Further::AtADifference(code) => code,
            });
            for code in further.into_iter().chain([unit.plain_bacnet_code()]) {
                named_by.entry(code).or_default().push(unit.code());
            }
        }
        assert_eq!(named_by.len(), 28);
        named_by.retain(|_, units| units.len() > 1);
        let twice = (Codes::DELTA_KELVIN.to_raw(), vec!["DEG_C", "K"]);
        assert_eq!(named_by, BTreeMap::from([twice]));
    }

    #[test]
    fn every_unit_is_found_by_its_own_code_and_by_no_other() {
        for &unit in Unit::ALL {
            assert_eq!(Unit::from_code(unit.code()), Some(unit));
        }
        // The last is the spelling of the engine.
        for other in [
            "", "deg_c", "DEG_C ", " DEG_C", "kiloPA", "°C", "none", "degC",
        ] {
            assert_eq!(Unit::from_code(other), None, "{other:?}");
        }
    }

    /// The settings register is in the bottom crate, which knows no unit. So it names one by its code, and this looks each
    /// one up. No setting has a physical unit yet, so there is one more that is made up.
    #[test]
    fn every_unit_that_a_setting_names_is_in_the_register_of_units() {
        const MADE_UP: Declaration = Declaration {
            key: "example.warmest",
            value: ValueType::Count(Figure {
                default: 26,
                lowest: 20,
                highest: 30,
                fixed_floor: None,
                narrower: &[],
            }),
            unit: Some("DEG_C"),
            safer_direction: SaferDirection::Lower,
            widens_remote_reach: false,
            always_an_authority_change: false,
            scopes: &[Scope::Site],
            personal: false,
            group: Group::Commissioning,
            changed: Changed::Configured,
            takes_effect: TakesEffect::AtOnce,
            owning_note: "docs/design/settings-and-rights.md",
        };
        let is_unknown =
            |it: &&Declaration| it.unit.is_some_and(|it| Unit::from_code(it).is_none());
        let unknown = |all: &[&'static Declaration]| -> Vec<_> {
            all.iter()
                .copied()
                .filter(is_unknown)
                .map(|it| it.key)
                .collect()
        };
        assert_eq!(unknown(settings::ALL), [""; 0]);
        assert_eq!(unknown(&[&MADE_UP]), [""; 0]);
        let in_furlongs = Declaration {
            unit: Some("furlong"),
            ..MADE_UP
        };
        assert!(is_unknown(&&in_furlongs));
    }

    #[test]
    fn each_scale_is_found_by_its_own_code_and_by_no_other() {
        for (scale, code) in [
            (Scale::Absolute, "absolute"),
            (Scale::Difference, "difference"),
        ] {
            // It is in the ledger of every node, so it stays as it is.
            assert_eq!((scale.code(), Scale::from_code(code)), (code, Some(scale)));
        }
        for other in ["", "Absolute", "difference "] {
            assert_eq!(Scale::from_code(other), None, "{other:?}");
        }
    }
}
