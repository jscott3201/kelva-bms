//! The mix: which points a device has, how often each changes and by how much, and how a reader is to get it.

use bacnet_types::enums::EngineeringUnits;

use crate::fields::{self, Field, Mistake, Object};

#[cfg(test)]
mod tests;

/// The most that a mix file may hold.
const MOST_BYTES: usize = 64 * 1024;
/// A mix has three levels: the file, its list and the classes. One more is read, so that a list where a class has to have
/// a number is refused by its key, and not as too many levels.
const LEVELS: u8 = 4;
const MOST_CLASSES: usize = 32;
const MOST_POINTS: u32 = 500;
const MOST_NOTE: usize = 1024;
const MOST_UNITS: usize = 64;
/// The longest time between two changes or two reads: a day, in seconds.
const DAY: u32 = 86_400;
/// The largest value. A REAL of 32 bits holds one of this size to within 32.
const MOST_VALUE: f64 = 1e9;
/// The smallest change.
const LEAST_CHANGE: f64 = 1e-6;

/// The points of a device, class by class.
#[derive(Clone, Debug, PartialEq)]
pub struct Mix {
    classes: Vec<Class>,
}

/// Points of one kind, which change and are read alike.
#[derive(Clone, Debug, PartialEq)]
pub struct Class {
    /// What its points are, for names and reports. No two classes of a mix share one.
    pub name: String,
    /// How many of them a device has, at least 1.
    pub points: u32,
    /// What holds each of them.
    pub object: ObjectKind,
    /// What an analog input or an accumulator says that it measures in. `NO_UNITS` when the file has none, and for the
    /// others, which have no such property.
    pub units: EngineeringUnits,
    /// The mean time between two changes of one point, in seconds, at least 1.
    pub change_every_seconds: u32,
    /// How a reader is to get them. The devices serve every point either way.
    pub read_by: ReadBy,
    /// The time between two polls, or between two check reads of a point with a subscription, in seconds, at least 1.
    pub read_every_seconds: u32,
    low: f64,
    high: f64,
    change: f64,
}

/// The kind of BACnet object that holds a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    /// A number that goes up and down.
    AnalogInput,
    /// Off and on, in turn.
    BinaryInput,
    /// One of several states, which moves to the one before or after it.
    MultiStateInput,
    /// A total that only rises.
    Accumulator,
}

/// How a reader is to get a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadBy {
    /// With a subscription for changes of value.
    Cov,
    /// By reading it again and again.
    Polling,
}

/// The value of a point, as its object holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    /// Of an analog input. Never NaN or infinite.
    Analog(f32),
    /// Of a binary input: whether it is on.
    Binary(bool),
    /// Of a multi-state input: the state, from 1.
    State(u32),
    /// Of an accumulator.
    Total(u64),
}

impl Mix {
    /// The mix that comes with the crate, `mix.json`.
    ///
    /// # Errors
    ///
    /// None, as a test shows.
    pub fn shipped() -> Result<Self, Mistake> {
        Self::read(include_bytes!("../mix.json"))
    }

    /// Reads a mix file. `mix.schema.json` describes it for an editor, and this refuses what a schema cannot.
    ///
    /// # Errors
    ///
    /// The first mistake, with its line, and with its key too unless it is one of syntax or the file has too many levels.
    pub fn read(bytes: &[u8]) -> Result<Self, Mistake> {
        let mut file = fields::object(bytes, MOST_BYTES, LEVELS)?;
        for for_people in ["$schema", "note"] {
            if let Some(field) = file.take_if_there(for_people) {
                field.text(MOST_NOTE)?;
            }
        }
        let list = file.take("classes")?;
        file.end()?;
        let mut classes: Vec<Class> = Vec::new();
        for class in list.objects(MOST_CLASSES)? {
            classes.push(Class::read(class, &classes)?);
        }
        Ok(Self { classes })
    }

    /// The classes, in the order of the file.
    pub fn classes(&self) -> &[Class] {
        &self.classes
    }
}

impl Class {
    /// Reads one class, which comes after `others`.
    fn read(mut file: Object<'_>, others: &[Self]) -> Result<Self, Mistake> {
        let name_field = file.take("name")?;
        let name = name_field.text(40)?;
        let is_plain = |it: char| it.is_ascii_lowercase() || it.is_ascii_digit() || it == '-';
        if !name.starts_with(|it: char| it.is_ascii_lowercase()) || !name.chars().all(is_plain) {
            return Err(
                name_field.wrong("has to begin with a letter and be of a to z, 0 to 9 and -")
            );
        }
        if others.iter().any(|other| other.name == name) {
            return Err(name_field.wrong("is the name of another class too"));
        }
        let points_field = file.take("points")?;
        let points = points_field.whole_number(1..=MOST_POINTS)?;
        if points + others.iter().map(|other| other.points).sum::<u32>() > MOST_POINTS {
            let what = format!("gives a device more than {MOST_POINTS} points");
            return Err(points_field.wrong(&what));
        }
        let object_field = file.take("object")?;
        let object = match object_field.text(40)? {
            "analog-input" => ObjectKind::AnalogInput,
            "binary-input" => ObjectKind::BinaryInput,
            "multi-state-input" => ObjectKind::MultiStateInput,
            "accumulator" => ObjectKind::Accumulator,
            _ => {
                return Err(object_field.wrong(
                    "has to be analog-input, binary-input, multi-state-input or accumulator",
                ));
            }
        };
        let has_units = matches!(object, ObjectKind::AnalogInput | ObjectKind::Accumulator);
        let units = match file.take_if_there("units") {
            None => EngineeringUnits::NO_UNITS,
            Some(field) if has_units => units_named(field.text(MOST_UNITS)?).ok_or_else(|| {
                field.wrong("has to be a unit by its BACnet name, such as degrees-celsius")
            })?,
            Some(field) => return Err(field.wrong("is for an analog-input or an accumulator")),
        };
        let change_every_seconds = file.take("change_every_seconds")?.whole_number(1..=DAY)?;
        let fields = [file.take("low")?, file.take("high")?, file.take("change")?];
        let low = fields[0].number(-MOST_VALUE..=MOST_VALUE)?;
        let high = fields[1].number(-MOST_VALUE..=MOST_VALUE)?;
        let change = fields[2].number(LEAST_CHANGE..=MOST_VALUE)?;
        if let Some(mistake) = object.refuses(&fields, low, high, change) {
            return Err(mistake);
        }
        let read_field = file.take("read_by")?;
        let read_by = match read_field.text(40)? {
            "cov" => ReadBy::Cov,
            "polling" => ReadBy::Polling,
            _ => return Err(read_field.wrong("has to be cov or polling")),
        };
        let read_every_seconds = file.take("read_every_seconds")?.whole_number(1..=DAY)?;
        file.end()?;
        Ok(Self {
            name: name.to_owned(),
            points,
            object,
            units,
            change_every_seconds,
            read_by,
            read_every_seconds,
            low,
            high,
            change,
        })
    }

    /// The COV_Increment of an analog input: half of a change, so that no rounding to a REAL hides one.
    pub fn cov_increment(&self) -> f32 {
        (self.change / 2.0) as f32
    }

    /// How many states a multi-state input has, at least 2. `None` for the others.
    pub fn states(&self) -> Option<u32> {
        (self.object == ObjectKind::MultiStateInput).then_some(self.high as u32)
    }

    /// How much each change adds to an accumulator, at least 1. `None` for the others.
    pub fn pulses(&self) -> Option<u64> {
        (self.object == ObjectKind::Accumulator).then_some(self.change as u64)
    }

    /// How many values there are from the lowest to the highest, one change apart: at least 2.
    pub(crate) fn places(&self) -> u64 {
        1 + self.object.steps(self.low, self.high, self.change) as u64
    }

    /// The value at `place`, counted from the lowest one. Only an accumulator goes past the highest.
    pub(crate) fn value(&self, place: u64) -> Value {
        let whole = self.low as u64 + place * self.change as u64;
        match self.object {
            ObjectKind::AnalogInput => {
                let value = self.low + place as f64 * self.change;
                Value::Analog(value.min(self.high) as f32)
            }
            ObjectKind::BinaryInput => Value::Binary(whole == 1),
            ObjectKind::MultiStateInput => Value::State(whole as u32),
            ObjectKind::Accumulator => Value::Total(whole),
        }
    }
}

impl ObjectKind {
    /// How many changes fit between `low` and `high`.
    ///
    /// In binary a quotient can be a hair below the whole number that it is in decimal: from 0.1 to 0.3, a change of
    /// 0.2 fits 0.9999999999999999 times. So an analog input gets a millionth of a change on top. The others have
    /// whole numbers, which are exact.
    fn steps(self, low: f64, high: f64, change: f64) -> f64 {
        let hair = if self == Self::AnalogInput { 1e-6 } else { 0.0 };
        ((high - low) / change + hair).floor()
    }

    /// What is wrong with the values of an object of this kind, in the field that has to change. `fields` are those of
    /// `low`, `high` and `change`.
    fn refuses(self, fields: &[Field<'_>; 3], low: f64, high: f64, change: f64) -> Option<Mistake> {
        let [low_field, high_field, change_field] = fields;
        let is_whole = |value: f64| value.fract() == 0.0;
        let is_states = is_whole(high) && (2.0..=1024.0).contains(&high);
        let least = low.abs().max(high.abs()) * LEAST_CHANGE;
        Some(match self {
            Self::BinaryInput if low != 0.0 => low_field.wrong("has to be 0 for a binary-input"),
            Self::BinaryInput if high != 1.0 => high_field.wrong("has to be 1 for a binary-input"),
            Self::BinaryInput if change != 1.0 => {
                change_field.wrong("has to be 1 for a binary-input")
            }
            Self::MultiStateInput if low != 1.0 => {
                low_field.wrong("has to be 1 for a multi-state-input")
            }
            Self::MultiStateInput if !is_states => {
                high_field.wrong("has to be a whole number from 2 to 1024 for a multi-state-input")
            }
            Self::MultiStateInput if change != 1.0 => {
                change_field.wrong("has to be 1 for a multi-state-input")
            }
            Self::Accumulator if !is_whole(low) || low < 0.0 => {
                low_field.wrong("has to be a whole number from 0 for an accumulator")
            }
            Self::Accumulator if !is_whole(high) => {
                high_field.wrong("has to be a whole number for an accumulator")
            }
            Self::Accumulator if !is_whole(change) => {
                change_field.wrong("has to be a whole number for an accumulator")
            }
            _ if high <= low => high_field.wrong("has to be above low"),
            _ if self.steps(low, high, change) < 1.0 => {
                change_field.wrong("has to fit between low and high at least once")
            }
            Self::AnalogInput if change < least => {
                change_field.wrong("has to be at least a millionth of the larger of low and high")
            }
            _ => return None,
        })
    }
}

/// The unit that the protocol calls `name`, in small letters with a `-` between two words and in no other spelling.
/// The names are those of the BACnet stack and not of the node, whose own table of units a run may be there to check.
fn units_named(name: &str) -> Option<EngineeringUnits> {
    let spelled = |known: &str| known.to_ascii_lowercase().replace('_', "-");
    let mut all = EngineeringUnits::ALL_NAMED.iter();
    all.find(|(known, _)| spelled(known) == name)
        .map(|(_, units)| *units)
}
