//! Units: the format's closed list, and which of them a point of the library's dictionaries has.

use std::collections::HashMap;
use std::fmt;
use std::sync::LazyLock;

use serde::Deserialize;

/// The units of a reading or a command.
const PLAIN: [&str; 12] = [
    "bool", "1", "%", "°C", "K", "Pa", "kPa", "L/s", "kW", "tons", "s", "ppm",
];

/// The units of their change for each hour.
const RATES: [&str; 12] = [
    "bool/h", "1/h", "%/h", "°C/h", "K/h", "Pa/h", "kPa/h", "L/s/h", "kW/h", "tons/h", "s/h",
    "ppm/h",
];

/// The units that only the design values of a few rules have.
const OF_DESIGN_VALUES: [&str; 5] = ["kW/ton", "kW/ton per °C", "kW/ton per %", "1/°C", "1/%"];

/// A unit of the format's closed list. Nothing is ever converted from one to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit(&'static str);

impl Unit {
    /// Of a state, which is true or false.
    pub const BOOL: Self = Self("bool");
    /// Of a factor or a share of 1.
    pub const ONE: Self = Self("1");
    /// Percent.
    pub const PERCENT: Self = Self("%");
    /// Kelvin, the unit of every difference between two temperatures.
    pub const KELVIN: Self = Self("K");
    /// Seconds.
    pub const SECONDS: Self = Self("s");

    /// Its spelling in the format, such as `°C`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// Every unit, in the order of the list.
    fn all() -> impl Iterator<Item = Self> {
        let all = PLAIN.iter().chain(&RATES).chain(&OF_DESIGN_VALUES);
        all.map(|unit| Self(unit))
    }

    /// The unit that is spelled `word`, if the list has it.
    pub(crate) fn new(word: &str) -> Option<Self> {
        Self::all().find(|unit| unit.0 == word)
    }

    /// The units that a reading or a command can have.
    pub(crate) fn plain() -> Vec<Self> {
        PLAIN.map(Self).to_vec()
    }

    /// The unit of a difference between two values in this one. Two states have none.
    pub(crate) fn of_a_difference(self) -> Option<Self> {
        match self.0 {
            "bool" => None,
            "°C" => Some(Self::KELVIN),
            _ => Some(self),
        }
    }

    /// The unit of a change for each hour of a value in this one, which has to be a plain one.
    pub(crate) fn for_each_hour(self) -> Option<Self> {
        let is_its = |rate: &&&str| rate.strip_suffix("/h") == Some(self.0);
        RATES.iter().find(is_its).map(|rate| Self(rate))
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// What is read of a point dictionary of the library.
#[derive(Deserialize)]
struct Dictionary {
    equipment_class: Option<Class>,
    imports: Vec<String>,
    points: Vec<Point>,
}

#[derive(Deserialize)]
struct Class {
    ontology: String,
    name: String,
}

#[derive(Deserialize)]
struct Point {
    name: String,
    unit: String,
}

/// The points of every dictionary of the library, with their units.
pub(crate) struct Points(Vec<OfAClass>);

struct OfAClass {
    /// The equipment class, such as `brick:Chiller`. The dictionaries of spaces and of whole systems have none.
    class: Option<String>,
    /// The unit of each point, or `None` for one whose unit varies from site to site.
    units: HashMap<String, Option<Unit>>,
}

impl Points {
    /// Those of the library that this build has, which are read once. `None` when they cannot be read, and a test holds
    /// that they can.
    pub(crate) fn of_the_library() -> Option<&'static Self> {
        static READ: LazyLock<Option<Points>> =
            LazyLock::new(|| Points::new(open_control_library::dictionaries()));
        READ.as_ref()
    }

    /// Reads `dictionaries`, each with its family. Each has its own points and those of the ones that it imports.
    pub(crate) fn new(dictionaries: &[(&str, &[u8])]) -> Option<Self> {
        let mut read = HashMap::new();
        for (family, bytes) in dictionaries {
            let dictionary: Dictionary = serde_json::from_slice(bytes).ok()?;
            read.insert(format!("points/{family}.points.json"), dictionary);
        }
        let mut all = Vec::new();
        for dictionary in read.values() {
            let imported = dictionary.imports.iter().map(|path| read.get(path));
            let mut units = HashMap::new();
            for source in std::iter::once(Some(dictionary)).chain(imported) {
                for point in &source?.points {
                    let unit = match point.unit.as_str() {
                        "varies" => None,
                        "degC" => Some(Unit::new("°C")?),
                        unit => Some(Unit::new(unit)?),
                    };
                    units.insert(point.name.clone(), unit);
                }
            }
            let class = dictionary.equipment_class.as_ref();
            let class = class.map(|class| format!("{}:{}", class.ontology, class.name));
            all.push(OfAClass { class, units });
        }
        Some(Self(all))
    }

    /// The units that `point` has on equipment of these `classes`, or else on any, each once and in the order of the list.
    /// A point that no dictionary has can have any plain unit, and so can one whose unit varies.
    pub(crate) fn units_of(&self, point: &str, classes: &[&str]) -> Vec<Unit> {
        let found = self.0.iter().filter_map(|OfAClass { class, units }| {
            let is_asked = class.as_deref().is_some_and(|it| classes.contains(&it));
            units.get(point).map(|unit| (is_asked, *unit))
        });
        let (asked, others): (Vec<_>, Vec<_>) = found.partition(|(is_asked, _)| *is_asked);
        let found = if asked.is_empty() { others } else { asked };
        let units: Option<Vec<Unit>> = found.into_iter().map(|(_, unit)| unit).collect();
        match units {
            Some(units) if !units.is_empty() => {
                Unit::all().filter(|it| units.contains(it)).collect()
            }
            _ => Unit::plain(),
        }
    }
}
