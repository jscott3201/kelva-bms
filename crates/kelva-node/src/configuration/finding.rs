//! What can be wrong with a file, and where.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::fmt;
use std::time::Duration;

use kelva_base::id::{DeviceId, ParseIdError, PointId};
use kelva_base::time_zone::{NoSuchZone, NotAZoneName};
use kelva_faults::journal::EventTooLong;
use kelva_points::command::TableRefused;
use kelva_points::point::Kind;
use kelva_points::table::InvalidPoint;
use kelva_points::text::FieldText;
use kelva_runtime::binding::BindingError;
use kelva_runtime::rule::{ProgramKey, RuleError};

/// How many findings a [`Refused`] holds. The others are counted.
pub const MAX_FINDINGS: usize = 100;

/// A place in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The line, counted from 1. For something that is missing it is the line of the table that lacks
    /// it, and 1 when that is the file itself.
    pub line: usize,
    /// The path of the key, such as `points[2].unit`, with the entries of a list counted from 0. It is
    /// empty for the file itself, and for text that is not TOML. A key that the node does not know is cut
    /// when it is long, and cleaned and put in quotation marks when it is not plain.
    pub key: String,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}", self.line)?;
        if !self.key.is_empty() {
            write!(f, ", {}", self.key)?;
        }
        Ok(())
    }
}

/// Where something is that a check looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// A place in the file.
    File(Place),
    /// A row of a site configuration or a field of it, named as a plan names it.
    Row(kelva_model::check::Place),
    /// All rows of the record with this name.
    Record(&'static str),
}

impl At {
    /// The line, or the row, without the key or the field in it.
    fn whole(&self) -> String {
        match self {
            Self::File(place) => format!("line {}", place.line),
            Self::Row(place) => place.row.to_string(),
            Self::Record(name) => (*name).to_owned(),
        }
    }
}

impl From<&Self> for At {
    fn from(at: &Self) -> Self {
        at.clone()
    }
}

impl From<&Place> for At {
    fn from(place: &Place) -> Self {
        Self::File(place.clone())
    }
}

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(place) => place.fmt(f),
            Self::Row(place) => place.fmt(f),
            Self::Record(name) => f.write_str(name),
        }
    }
}

/// One thing that is wrong with a file, or with the rows of a site configuration.
#[derive(Debug)]
pub struct Finding {
    /// Where it is.
    pub place: At,
    /// What it is.
    pub problem: Problem,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.place, self.problem)
    }
}

/// Why the node does not take a file, or the rows of a site configuration: everything that the check found, in the order of
/// the lines, with what is in a row before that.
///
/// A check that needs a value which was refused has not run. So a file can have a finding more once
/// these are corrected.
#[derive(Debug)]
pub struct Refused {
    /// The findings, at least one and at most [`MAX_FINDINGS`].
    pub findings: Vec<Finding>,
    /// How many more there are.
    pub more: usize,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        counted(f, &self.findings, self.more)
    }
}

/// A line for each of these reasons, and one that counts them together with so many `more`.
pub(super) fn counted<T: fmt::Display>(
    f: &mut fmt::Formatter<'_>,
    reasons: impl IntoIterator<Item = T>,
    more: usize,
) -> fmt::Result {
    let mut shown = 0;
    for reason in reasons {
        writeln!(f, "{reason}")?;
        shown += 1;
    }
    let count = shown + more;
    let noun = if count == 1 { "finding" } else { "findings" };
    write!(f, "{count} {noun}")?;
    if more > 0 {
        write!(f, ", of which {shown} are shown")?;
    }
    Ok(())
}

impl Error for Refused {}

/// The most characters of a text out of the file that a finding shows.
pub(super) const LONGEST_SHOWN: usize = 60;

/// Text out of the file in quotation marks, cleaned and cut, so that a terminal or a log can show it.
pub(super) fn shown(raw: &str) -> String {
    let cleaned = FieldText::new(raw);
    let mut rest = cleaned.as_str().chars();
    let text: String = rest.by_ref().take(LONGEST_SHOWN).collect();
    let is_cut = rest.next().is_some() || cleaned.is_cut();
    format!("{text:?}{}", if is_cut { " (cut)" } else { "" })
}

/// What is wrong with a value, a section or the file.
///
/// No text here holds a value of a key that the node does not know: somebody may have written a password
/// there.
#[derive(Debug)]
pub enum Problem {
    /// The file is longer than [`MAX_BYTES`](super::MAX_BYTES).
    TooLarge,
    /// The bytes are not UTF-8.
    NotUtf8,
    /// The file begins with a byte order mark.
    ByteOrderMark,
    /// Lists, tables or dotted keys are nested deeper than any field of the file is.
    TooDeep,
    /// The text is not TOML, or it gives one key twice. The words are the parser's.
    NotToml(String),
    /// A table with this name is there already. The entries of a list have two brackets on each side.
    TableTwice(String),

    /// The node knows no such key here.
    UnknownKey,
    /// The field or the section is missing, and no design note names a default for it.
    Missing,
    /// The field is missing, and what stands in another field calls for it.
    NeededBy(&'static str),
    /// The field has no meaning beside what stands in another field.
    NotWith(&'static str),
    /// The value is of another TOML type.
    WrongType {
        /// The type that the field has.
        expected: &'static str,
        /// The type that the file gives.
        found: &'static str,
    },
    /// The value is none of those that the field takes.
    NotOneOf {
        /// What the file gives, cleaned and cut.
        found: String,
        /// What the field takes.
        allowed: Vec<&'static str>,
    },
    /// The number is outside its range, which the text names.
    OutOfRange(String),
    /// The two numbers are not a lowest and a highest one.
    NotARange,
    /// The text is no id, or the id of something of another kind.
    NotAnId(ParseIdError),
    /// The text does not have the form that the field takes, which the text here names.
    WrongForm(&'static str),
    /// The text cannot name the time zone of a site.
    NotAZoneName(NotAZoneName),
    /// The zone data in use does not have the time zone, spelled so.
    NoSuchZone(Box<NoSuchZone>),
    /// The text is empty or blank, or longer than [`FieldText::MAX_LEN`]. Or it has no letter and no digit, nothing that
    /// can be seen, or a character that hides in the text or moves what is around it.
    UnusableText,
    /// The list has more entries than this.
    TooMany(usize),
    /// Objects of this type have values of another kind than the point says.
    KindOfObject(Kind),
    /// The date and time has no offset from UTC, or is before 1970.
    NotAnInstant,
    /// The address is not a loopback address. There is no sign-in yet, so no other machine may reach the
    /// API.
    NotLoopback,

    /// What may be there once is there already: the id of a point, a point of the allow list, or an
    /// input of the rule. The place is that of the first one.
    Duplicate(At),
    /// What was checked, which the text names, has no such point.
    NoSuchPoint(&'static str, PointId),
    /// The file has no such device.
    NoSuchDevice(DeviceId),
    /// The library of this build has no such rule. The id is cleaned and cut.
    NoSuchRule(String),
    /// The library has the rule, and this node does not run it.
    RuleNotOffered(RuleError),
    /// The rule could say something that the node journal has no room for. Such a rule would lose an event in the middle of
    /// a fault, so it does not run at all.
    EventTooLong(EventTooLong),
    /// The program is not the one of the rule in this build, which has this key.
    OtherProgram(ProgramKey),
    /// The rule has no such input. It has these.
    NoSuchInput(Vec<String>),
    /// No point feeds this input of the rule.
    InputNotBound(String),

    /// Another point has the same address. The place is that of the first one.
    DuplicateAddress(At),
    /// The node, the device and the broadcast of the network do not have an address each. The place is that
    /// of the other one.
    SameAddress(At),
    /// This address is on the loopback interface and the others are not, or the other way round.
    OnlySomeLoopback,
    /// The point is on an input object, which takes no commands.
    TakesNoCommand,
    /// The point holds text, and the node writes none.
    TextTakesNoCommand,
    /// The priorities break a rule of the level table. It is the first one that they break.
    LevelTable(TableRefused),
    /// The stale-after is so short that one missed read would make the point stale. This is the shortest
    /// that is not.
    NoRoomForAMissedRead(Duration),
    /// A fault could rest on one or two readings that were only held: the value of this input may grow
    /// older than the shortest delay of the rule allows, or is read too seldom for it.
    RefreshedTooSlowly {
        /// The input of the rule.
        input: String,
        /// The shortest delay of the rule.
        delay: Duration,
        /// How often the node reads the point.
        poll_interval: Duration,
    },
    /// The runtime does not bind the point to the input.
    NotBindable(BindingError),
    /// The table of points refuses the point.
    UnusablePoint(InvalidPoint),
    /// The row is none that a site revision can have.
    NotARow(kelva_model::check::Problem),
    /// The record is declared, and says nothing of a site.
    NotOfASite,
    /// The node runs one of these, and this is another one. The place is that of the first.
    OnlyOne(At),
    /// The node has no setting with this key.
    NoSuchSetting,
    /// The check itself could not finish. The file may be sound, and is not taken.
    Unfinished,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(f, "the file is longer than {} bytes", super::MAX_BYTES),
            Self::NotUtf8 => write!(f, "the file is not UTF-8 text"),
            Self::ByteOrderMark => write!(
                f,
                "the file begins with a byte order mark; save it as UTF-8 without one"
            ),
            Self::TooDeep => write!(f, "the file nests lists, tables or keys too deep"),
            Self::NotToml(message) => write!(f, "not valid TOML: {message}"),
            Self::TableTwice(name) => write!(
                f,
                "the table {name} is there already; if it is a list, begin every entry with [[{name}]]"
            ),
            Self::UnknownKey => write!(f, "the node knows no such key here"),
            Self::Missing => write!(f, "it is missing, and it has no default"),
            Self::NeededBy(what) => write!(f, "it is missing, and {what} needs it"),
            Self::NotWith(what) => write!(f, "it has no place beside {what}; remove it"),
            Self::WrongType { expected, found } => write!(f, "expected {expected}, found {found}"),
            Self::NotOneOf { found, allowed } => {
                write!(f, "{found} is none of: {}", allowed.join(", "))
            }
            Self::OutOfRange(range) => write!(f, "expected {range}"),
            Self::NotARange => write!(
                f,
                "expected two numbers, the lowest and the highest, with the first below the second"
            ),
            Self::NotAnId(error) => error.fmt(f),
            Self::WrongForm(expected) => write!(f, "expected {expected}"),
            Self::NotAZoneName(error) => error.fmt(f),
            Self::NoSuchZone(error) => {
                // A name can be longer than what a finding shows of the file. No colon comes before the one that follows it.
                let name = error.name().as_str();
                let [whole, cut] = [name.to_owned(), shown(name)].map(|it| format!(" {it}: "));
                f.write_str(&error.to_string().replacen(&whole, &cut, 1))
            }
            Self::UnusableText => write!(
                f,
                "expected a text with a letter or a digit in it, of at most {} bytes, and without \
                 control characters or others that cannot be seen",
                FieldText::MAX_LEN
            ),
            Self::TooMany(most) => write!(f, "it has more than {most} entries"),
            Self::KindOfObject(kind) => {
                write!(
                    f,
                    "an object of this type has values of the kind {}",
                    name_of(*kind)
                )
            }
            Self::NotAnInstant => write!(
                f,
                "expected a date and time with its offset from UTC, such as 2026-12-19T14:30:00Z"
            ),
            Self::NotLoopback => write!(
                f,
                "the API has no sign-in yet, so it opens on this machine only: expected an address \
                 such as 127.0.0.1:8080"
            ),
            Self::Duplicate(first) => write!(f, "{} has the same one already", first.whole()),
            Self::NoSuchPoint(what, point) => write!(f, "{what} has no point {point}"),
            Self::NoSuchDevice(device) => write!(f, "the file has no device {device}"),
            Self::NoSuchRule(id) => write!(f, "the library in this build has no rule {id}"),
            Self::RuleNotOffered(error) => write!(f, "this node does not run the rule: {error}"),
            Self::EventTooLong(error) => write!(f, "this node does not run the rule: {error}"),
            Self::OtherProgram(key) => write!(
                f,
                "this is not the program of the rule in this build, which is {key}"
            ),
            Self::NoSuchInput(inputs) => {
                write!(
                    f,
                    "the rule has no such input; it has: {}",
                    inputs.join(", ")
                )
            }
            Self::InputNotBound(input) => write!(f, "no point feeds the input {input} of the rule"),
            Self::DuplicateAddress(first @ At::File(_)) => {
                write!(f, "the point in {} has the same address", first.whole())
            }
            Self::DuplicateAddress(first) => write!(f, "{} has the same address", first.whole()),
            Self::SameAddress(other) => write!(f, "the same address is in {other}"),
            Self::OnlySomeLoopback => write!(
                f,
                "the interface, the broadcast and the device are all loopback addresses, or none is"
            ),
            Self::TakesNoCommand => write!(
                f,
                "the point is on an input object, which takes no commands"
            ),
            Self::TextTakesNoCommand => {
                write!(f, "the point holds text, and the node cannot command text")
            }
            Self::LevelTable(refused) => write!(
                f,
                "{refused}; the priorities rise from emergency to schedule, each one is 3, 4 or from 7 to \
                 15, and no two are the same"
            ),
            Self::NoRoomForAMissedRead(least) => write!(
                f,
                "one missed read would make the point stale; expected at least {} s",
                least.as_secs_f64().ceil()
            ),
            Self::RefreshedTooSlowly {
                input,
                delay,
                poll_interval,
            } => write!(
                f,
                "cannot bind: input refreshed too slowly for this rule. For {input} the rule needs \
                 a stale-after below {} s, and a read at least every {} s; the node reads every {} s",
                delay.as_secs_f64(),
                delay.as_secs_f64() / f64::from(super::whole_file::READS_PER_DELAY),
                poll_interval.as_secs_f64()
            ),
            Self::NotBindable(error) => error.fmt(f),
            Self::UnusablePoint(error) => error.fmt(f),
            Self::NotARow(problem) => problem.fmt(f),
            Self::NotOfASite => write!(
                f,
                "a row of this record says nothing of the network, the points and the rule, and nothing else is read here"
            ),
            Self::OnlyOne(first) => {
                write!(f, "the node runs one, and {} is there too", first.whole())
            }
            Self::NoSuchSetting => write!(f, "the node has no setting with this key"),
            Self::Unfinished => write!(
                f,
                "the check could not finish, which is a defect of the node and not of the file"
            ),
        }
    }
}

/// The name of a kind in the file.
pub(super) const fn name_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Number => "number",
        Kind::Boolean => "boolean",
        Kind::Multistate => "multistate",
        Kind::Text => "text",
    }
}

/// The findings while the check runs.
#[derive(Debug)]
pub(super) struct Findings {
    kept: RefCell<Vec<Finding>>,
    more: Cell<usize>,
}

impl Findings {
    pub(super) const fn new() -> Self {
        Self {
            kept: RefCell::new(Vec::new()),
            more: Cell::new(0),
        }
    }

    pub(super) fn add(&self, place: impl Into<At>, problem: Problem) {
        let mut kept = self.kept.borrow_mut();
        if kept.len() < MAX_FINDINGS {
            kept.push(Finding {
                place: place.into(),
                problem,
            });
        } else {
            self.left_out(1);
        }
    }

    /// Counts so many more that nobody lists.
    pub(super) fn left_out(&self, more: usize) {
        self.more.set(self.more.get().saturating_add(more));
    }

    /// Gives what was found, or `None` when that is nothing.
    pub(super) fn into_refused(self) -> Option<Refused> {
        let mut findings = self.kept.into_inner();
        // The sort keeps the order of those in one line, and of those in rows.
        findings.sort_by_key(|finding| match &finding.place {
            At::File(place) => place.line,
            At::Row(_) | At::Record(_) => 0,
        });
        (!findings.is_empty()).then(|| Refused {
            findings,
            more: self.more.get(),
        })
    }
}

#[cfg(test)]
mod tests {
    use kelva_model::rows::RowId;

    use super::*;

    #[test]
    fn a_finding_names_a_row_and_a_field_where_the_file_has_a_line_and_a_key() {
        let of_row = |key: &str, field: Option<&str>| {
            At::Row(kelva_model::check::Place {
                row: RowId {
                    record: "point".to_owned(),
                    key: key.to_owned(),
                },
                field: field.map(str::to_owned),
            })
        };
        let of_file = |line, key: &str| {
            At::File(Place {
                line,
                key: key.to_owned(),
            })
        };
        let findings = Findings::new();
        findings.add(of_file(9, "b"), Problem::Duplicate(of_file(4, "a")));
        findings.add(of_file(8, "b"), Problem::DuplicateAddress(of_file(4, "a")));
        findings.add(of_file(7, "b"), Problem::SameAddress(of_file(4, "a")));
        findings.add(of_row("two", Some("unit")), Problem::Missing);
        let one = || of_row("one", Some("object_instance"));
        findings.add(of_row("two", None), Problem::Duplicate(one()));
        findings.add(of_row("two", None), Problem::DuplicateAddress(one()));
        findings.add(of_row("two", None), Problem::SameAddress(one()));
        let refused = findings.into_refused().unwrap().to_string();
        assert_eq!(
            refused.lines().collect::<Vec<_>>(),
            [
                "point \"two\", unit: it is missing, and it has no default",
                "point \"two\": point \"one\" has the same one already",
                "point \"two\": point \"one\" has the same address",
                "point \"two\": the same address is in point \"one\", object_instance",
                "line 7, b: the same address is in line 4, a",
                "line 8, b: the point in line 4 has the same address",
                "line 9, b: line 4 has the same one already",
                "7 findings",
            ]
        );
    }
}
