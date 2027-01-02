//! What a case says. Every time is in whole seconds from the start of the case.

use std::time::SystemTime;

use kelva_base::time_zone::{LocalDateTime, TimeZone};

use crate::kind::Kind;
use crate::units::Unit;

/// A case that passed every check. A part that a runner can refuse has the line on which it begins in the file.
#[derive(Clone, Debug)]
pub struct Case {
    /// Its id, which is also the file's name without `.case.json`.
    pub id: String,
    /// One line for people.
    pub title: String,
    /// The plant or the recording that it is for.
    pub source: Source,
    /// When it is, and its steps.
    pub clock: Clock,
    /// The equipment that it is about: one item or more, each with an id of its own.
    pub equipment: Vec<Equipment>,
    /// What goes wrong, in the order of the file. No two act on one part at the same time.
    pub faults: Vec<Fault>,
    /// The normal error of sensors, which is no fault. Never in a recorded case.
    pub readings: Option<Readings>,
    /// What people and systems have said about the building. It is passed on, and no plant reads it.
    pub context: Vec<ContextLine>,
    /// A fix that is on offer for a time. It is passed on and never applied.
    pub offered_fix: Option<OfferedFix>,
}

/// Where the values of a case come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A plant that a runner steps.
    Simulated(Simulated),
    /// A dataset. Its faults describe what is in the data already.
    Recorded(Recorded),
}

/// The plant of a simulated case. The reader knows none, so each name here can be unknown to a runner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Simulated {
    /// The line on which `source` begins.
    pub line: usize,
    /// The name of the plant, never a path.
    pub plant: String,
    /// Exactly which one.
    pub identity: PlantIdentity,
    /// The name of the weather, never a path.
    pub weather: String,
    /// The digest of the weather file: `sha256:` and 64 digits.
    pub weather_digest: Option<String>,
    /// How long the plant runs before second 0, without a fault. 0 when the file does not say it.
    pub warmup_s: i64,
    /// The plant's own seed.
    pub seed: Option<u32>,
}

/// What identifies a plant exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlantIdentity {
    /// The digest of a model file: `sha256:` and 64 digits.
    Digest(String),
    /// The version of a plant that is written as source code.
    Version(String),
}

/// The dataset of a recorded case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    /// The line on which `source` begins.
    pub line: usize,
    /// Its DOI or web address. Nothing here opens it.
    pub dataset: String,
    /// Its release or revision, or the day on which it was fetched.
    pub version: String,
    /// The digest of the source file: `sha256:` and 64 digits.
    pub file_digest: String,
    /// The licence of the data.
    pub licence: String,
    /// Whether it was measured at a building or a test rig, and not simulated.
    pub measured: bool,
}

/// When a case is.
#[derive(Clone, Debug)]
pub struct Clock {
    /// The line on which `clock` begins.
    pub line: usize,
    /// The local time at second 0. Clocks in the zone show it exactly once, and every time of a case is in the years 1 to
    /// 9999.
    pub start: LocalDateTime,
    /// The instant of `start` in the zone.
    pub instant: SystemTime,
    /// The zone, from the data that is bundled with this build, so that a case is judged alike on every machine.
    pub zone: TimeZone,
    /// How long the case is: 1 s to 366 days, and a multiple of `step_s`.
    pub duration_s: i64,
    /// The time between two frames: 1 to 3,600 s. A case has at most 600,000 frames.
    pub step_s: i64,
}

/// A piece of equipment.
#[derive(Clone, Debug, PartialEq)]
pub struct Equipment {
    /// The line on which it begins.
    pub line: usize,
    /// Its id in the case.
    pub id: String,
    /// Its class with the prefix of the ontology, such as `brick:Air_Handling_Unit`.
    pub class: String,
    /// The names of the areas that it serves.
    pub serves: Vec<String>,
    /// Its design values by name, in the order of the file. They are passed on, and no plant is changed by them.
    pub facts: Vec<(String, Fact)>,
}

/// A design value of a unit.
#[derive(Clone, Debug, PartialEq)]
pub enum Fact {
    /// The dictionary name of the point that holds it. No dictionary was asked for it.
    Point(String),
    /// A table over the readings of a point.
    Table {
        /// The dictionary name of the point. No dictionary was asked for it.
        by: String,
        /// The unit of the readings, never `bool`. Whether it is that of the point was not checked.
        by_unit: Unit,
        /// Each reading with its value, 2 to 64 of them, and the readings rise.
        rows: Vec<[f64; 2]>,
        /// The unit of the values, never `bool`.
        unit: Unit,
    },
    /// One value.
    Value(Quantity),
}

/// A value with its unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quantity {
    /// The value: a state with the unit `bool`, and a number with every other.
    pub value: Amount,
    /// Its unit.
    pub unit: Unit,
}

/// A number or a state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Amount {
    /// At most 10⁹ in size.
    Number(f64),
    /// On is `true`.
    State(bool),
}

/// The time from `from_s` until just before `to_s`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    /// The first second.
    pub from_s: i64,
    /// The first second after it, which is later than `from_s`. `None` for one that goes on to the end.
    pub to_s: Option<i64>,
}

/// A fault.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    /// The line on which it begins.
    pub line: usize,
    /// Its id in the case.
    pub id: String,
    /// The id of its equipment, which the case lists.
    pub equipment: String,
    /// What is at fault.
    pub part: Part,
    /// What goes wrong with it.
    pub kind: Kind,
    /// How much. Always there in a simulated case when the kind has a size, and never when it has none.
    ///
    /// Its unit is the one that the kind has on this part, by the dictionaries of the library. For a point that none of them
    /// has, or whose unit varies, it is one that the kind can have on some point.
    pub size: Option<Quantity>,
    /// The words of the dataset. Only in a recorded case, and always there when the size is missing that the kind has.
    pub stated_as: Option<String>,
    /// When it acts, inside the case: the values at `from_s` have it, and those at `to_s` do not.
    pub during: Interval,
    /// Who reads the wrong value. For a sensor alone, and there always in a simulated case.
    pub seen_by: Option<SeenBy>,
    /// How a reading drops out. For [`Kind::Dropout`] alone, and there always.
    pub form: Option<Form>,
    /// The seed of its own noise. For [`Kind::Noise`] alone, and there always.
    pub seed: Option<u32>,
}

/// What is at fault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Every sensor of the equipment, which only a [`Kind::Dropout`] has: a device that is silent.
    AllPoints,
    /// For a sensor or a command the dictionary name of the point, and for the others the Brick class of the part, without
    /// its prefix.
    Named(String),
}

/// Who reads the wrong value of a sensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeenBy {
    /// The controller alone.
    Controller,
    /// The recorder alone, and a rule that reads what it writes.
    Recorder,
    /// Both.
    Both,
}

/// How a reading drops out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// No answer comes.
    NoAnswer,
    /// A value comes, marked as bad.
    FaultFlag,
}

/// The normal error of sensors over the whole case, in what the recorder writes alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Readings {
    /// The line on which `readings` begins.
    pub line: usize,
    /// The seed of its noise. Always there when a change has noise.
    pub seed: Option<u32>,
    /// What is changed, each point at most once.
    pub changes: Vec<Change>,
}

/// The error of one point. It has noise, an offset or both.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// The dictionary name of the point.
    pub point: String,
    /// The unit of both numbers: that of the point, or kelvin for a temperature.
    pub unit: Unit,
    /// The standard deviation of independent normal noise, 0 or more.
    pub noise_sd: Option<f64>,
    /// What is added to each reading.
    pub offset: Option<f64>,
}

/// Something that was said about the building.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextLine {
    /// Its id in the case.
    pub id: String,
    /// What it is.
    pub kind: ContextKind,
    /// One sentence. A note always has one.
    pub says: Option<String>,
    /// Where and when it holds. Every kind but a note has it.
    pub period: Option<Period>,
    /// Whether people are there. `None` is "not stated" for a hold and an override, and never `false`. A schedule and a
    /// booking always mean that they are, and do not say it.
    pub occupied: Option<bool>,
    /// The role of who said it, never a name.
    pub by: Option<String>,
    /// When it became known. `None`: never to what is under test.
    pub known_from_s: Option<i64>,
    /// The id of a line that it replaces. Whether there is one was not checked.
    pub replaces: Option<String>,
}

/// What a line of context is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextKind {
    /// A sentence.
    Note,
    /// One occupied period of a schedule.
    Schedule,
    /// A booking.
    Booking,
    /// A day that is not as the calendar has it.
    CalendarException,
    /// Somebody holds a value.
    Hold,
    /// Somebody set something aside.
    Override,
}

/// Where and when a line of context holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Period {
    /// The name of an area, which no listed equipment has to serve.
    pub area: String,
    /// When: within 3,650 days of the start of the case, before and after it.
    pub during: Interval,
}

/// A fix that is on offer.
#[derive(Clone, Debug, PartialEq)]
pub struct OfferedFix {
    /// The id of its equipment, which the case lists.
    pub equipment: String,
    /// The dictionary name of the point to set.
    pub point: String,
    /// The value to set: a state with the unit `bool`, and a number with every other.
    pub value: Amount,
    /// The unit as the file has it: one line of at most 64 characters. Whether it is a unit at all was not checked.
    pub unit: String,
    /// The first second at which it is on offer, inside the case.
    pub offered_from_s: i64,
    /// The first second at which it is no longer on offer.
    pub until_s: i64,
    /// When its effect ends. `None`: when somebody changes it.
    pub ends_s: Option<i64>,
}
