//! What can be wrong with a file, and where.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::fmt;
use std::time::Duration;

use kelva_base::id::{DeviceId, ParseIdError, PointId};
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

/// The step of the check that found something. Each one looks at what the steps before it left sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pass {
    /// The file is text, and the text is TOML. Nothing else is looked at when it is not.
    Text,
    /// Each section by itself has the fields it must have, and each is of its kind and in its range.
    Schema,
    /// Every reference leads to something, and every id is used once.
    References,
    /// The parts fit together.
    WholeFile,
}

impl Pass {
    /// The name for a script.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Schema => "schema",
            Self::References => "references",
            Self::WholeFile => "whole_file",
        }
    }
}

/// One thing that is wrong with a file.
#[derive(Debug)]
pub struct Finding {
    /// The step that found it.
    pub pass: Pass,
    /// Where it is.
    pub place: Place,
    /// What it is.
    pub problem: Problem,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.place, self.problem)
    }
}

/// Why the node does not take a file: everything that the check found, in the order of the lines.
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
        for finding in &self.findings {
            writeln!(f, "{finding}")?;
        }
        let count = self.findings.len() + self.more;
        let noun = if count == 1 { "finding" } else { "findings" };
        write!(f, "{count} {noun}")?;
        if self.more > 0 {
            write!(f, ", of which the first {} are shown", self.findings.len())?;
        }
        Ok(())
    }
}

impl Error for Refused {}

/// Text out of the file, cleaned and cut, so that a terminal or a log can show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    text: String,
    is_cut: bool,
}

impl Shown {
    /// The most characters that are shown.
    pub(super) const LONGEST: usize = 60;

    pub(super) fn new(raw: &str) -> Self {
        let cleaned = FieldText::new(raw);
        let mut rest = cleaned.as_str().chars();
        let text = rest.by_ref().take(Self::LONGEST).collect();
        Self {
            text,
            is_cut: rest.next().is_some() || cleaned.is_cut(),
        }
    }
}

/// In quotation marks, with those inside it escaped.
impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.text)?;
        if self.is_cut {
            f.write_str(" (cut)")?;
        }
        Ok(())
    }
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
        /// What the file gives.
        found: Shown,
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
    /// The text is empty or blank, longer than [`FieldText::MAX_LEN`], or has a character that cannot be
    /// seen or that moves the text around it.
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

    /// Another entry has the same id. The number is the line of the first one.
    DuplicateId(usize),
    /// The list names this point already. The number is the line of the first time.
    DuplicateEntry(usize),
    /// The file has no such point.
    NoSuchPoint(PointId),
    /// The file has no such device.
    NoSuchDevice(DeviceId),
    /// The library of this build has no such rule.
    NoSuchRule(Shown),
    /// The library has the rule, and this node does not run it.
    RuleNotOffered(RuleError),
    /// The program is not the one of the rule in this build, which has this key.
    OtherProgram(ProgramKey),
    /// The rule has no such input. It has these.
    NoSuchInput(Vec<String>),
    /// The input is bound already. The number is the line of the first time.
    InputBoundTwice(usize),
    /// No point feeds this input of the rule.
    InputNotBound(String),

    /// Another point has the same address. The number is the line of the first one.
    DuplicateAddress(usize),
    /// The address of the device is the node's own.
    OwnAddress,
    /// The address of the device is the broadcast address of the network.
    AddressOfAll,
    /// The point is on an input object, which takes no commands.
    TakesNoCommand,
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
    /// The check itself could not finish. The file may be sound, and is not taken.
    Unfinished,
}

impl Problem {
    /// The name for a script. It stays the same when the words change.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::TooLarge => "too_large",
            Self::NotUtf8 => "not_utf8",
            Self::ByteOrderMark => "byte_order_mark",
            Self::TooDeep => "too_deep",
            Self::NotToml(_) => "not_toml",
            Self::UnknownKey => "unknown_key",
            Self::Missing | Self::NeededBy(_) => "missing",
            Self::NotWith(_) => "not_allowed_here",
            Self::WrongType { .. } => "wrong_type",
            Self::NotOneOf { .. } => "unknown_value",
            Self::OutOfRange(_) => "out_of_range",
            Self::NotARange => "not_a_range",
            Self::NotAnId(_) => "not_an_id",
            Self::WrongForm(_) => "wrong_form",
            Self::UnusableText => "unusable_text",
            Self::TooMany(_) => "too_many",
            Self::KindOfObject(_) => "kind_of_object",
            Self::NotAnInstant => "not_an_instant",
            Self::NotLoopback => "not_loopback",
            Self::DuplicateId(_) => "duplicate_id",
            Self::DuplicateEntry(_) => "duplicate_entry",
            Self::NoSuchPoint(_) => "no_such_point",
            Self::NoSuchDevice(_) => "no_such_device",
            Self::NoSuchRule(_) => "no_such_rule",
            Self::RuleNotOffered(_) => "rule_not_offered",
            Self::OtherProgram(_) => "other_program",
            Self::NoSuchInput(_) => "no_such_input",
            Self::InputBoundTwice(_) => "input_bound_twice",
            Self::InputNotBound(_) => "input_not_bound",
            Self::DuplicateAddress(_) => "duplicate_address",
            Self::OwnAddress => "own_address",
            Self::AddressOfAll => "address_of_all",
            Self::TakesNoCommand => "takes_no_command",
            Self::NoRoomForAMissedRead(_) => "no_room_for_a_missed_read",
            Self::RefreshedTooSlowly { .. } => "refreshed_too_slowly",
            Self::NotBindable(_) => "not_bindable",
            Self::UnusablePoint(_) => "unusable_point",
            Self::Unfinished => "unfinished",
        }
    }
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
            Self::DuplicateId(line) => write!(f, "line {line} has the same id"),
            Self::DuplicateEntry(line) => write!(f, "line {line} names this point already"),
            Self::NoSuchPoint(point) => write!(f, "the file has no point {point}"),
            Self::NoSuchDevice(device) => write!(f, "the file has no device {device}"),
            Self::NoSuchRule(id) => write!(f, "the library in this build has no rule {id}"),
            Self::RuleNotOffered(error) => write!(f, "this node does not run the rule: {error}"),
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
            Self::InputBoundTwice(line) => write!(f, "line {line} binds this input already"),
            Self::InputNotBound(input) => write!(f, "no point feeds the input {input} of the rule"),
            Self::DuplicateAddress(line) => {
                write!(f, "the point in line {line} has the same address")
            }
            Self::OwnAddress => write!(f, "this is the node's own address on the network"),
            Self::AddressOfAll => {
                write!(
                    f,
                    "this is the broadcast address of the network and not one device"
                )
            }
            Self::TakesNoCommand => write!(
                f,
                "the point is on an input object, which takes no commands"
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
    pass: Cell<Pass>,
    kept: RefCell<Vec<Finding>>,
    more: Cell<usize>,
}

impl Findings {
    pub(super) const fn new() -> Self {
        Self {
            pass: Cell::new(Pass::Text),
            kept: RefCell::new(Vec::new()),
            more: Cell::new(0),
        }
    }

    /// Findings belong to this step from now on.
    pub(super) fn begin(&self, pass: Pass) {
        self.pass.set(pass);
    }

    pub(super) fn add(&self, place: &Place, problem: Problem) {
        let mut kept = self.kept.borrow_mut();
        if kept.len() < MAX_FINDINGS {
            kept.push(Finding {
                pass: self.pass.get(),
                place: place.clone(),
                problem,
            });
        } else {
            self.more.set(self.more.get().saturating_add(1));
        }
    }

    /// Gives what was found, or `None` when that is nothing.
    pub(super) fn into_refused(self) -> Option<Refused> {
        let mut findings = self.kept.into_inner();
        // The sort keeps the order of those in one line.
        findings.sort_by_key(|finding| finding.place.line);
        (!findings.is_empty()).then(|| Refused {
            findings,
            more: self.more.get(),
        })
    }
}
