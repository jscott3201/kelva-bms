//! The bindings: which point feeds which input of a program on one piece of equipment, what each input demands of it, and
//! who decided that.

use std::error::Error;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use kelva_base::digest::Digest;
use kelva_base::id::{BindingId, EquipmentId};
use kelva_base::journal::{Name, Subject};
use kelva_base::store::Shape;
use kelva_base::text::is_unsafe;
use kelva_points::point::{PointUnit, Scale, Unit};
use kelva_points::text::FieldText;
use rusqlite::types::Value as Sql;
use rusqlite::{OptionalExtension, Transaction};

use super::program::revision;
use super::row::{Table, blob, digest_in, integer, text_in};
use super::{By, Record, Refused, Unreadable, digest_of};
use crate::author::Author;
use crate::binding::{DeviceFault, InputBinding, OutOfService, says_something};
use crate::journal::BindingStored;
use crate::rule::ProgramKey;

/// The most inputs of a binding.
pub const MAX_INPUTS: usize = 256;

/// The most bytes in the name of an input, and in every other text of a binding.
const MAX_WORD: usize = 256;

/// The bindings, in the order in which they were saved. With `AUTOINCREMENT` SQLite also keeps the highest number that the
/// table ever had, and so it is noticed when somebody has taken the newest one away.
///
/// The digest is that of the row and of every input. Who saved it is a person, with an id and a name, or a node file, with
/// its digest. The columns of an input say in the same way who approved a pass and who chose the point.
pub(super) const BINDINGS: Table = Table {
    shape: Shape {
        name: "runtime_binding",
        table: "\
CREATE TABLE runtime_binding (
    number INTEGER PRIMARY KEY AUTOINCREMENT CHECK (number > 0),
    id TEXT NOT NULL,
    program_key BLOB NOT NULL REFERENCES runtime_program_revision (program_key),
    equipment TEXT NOT NULL,
    saved_utc_us INTEGER NOT NULL,
    saved_by TEXT,
    saved_by_name TEXT,
    saved_by_file BLOB CHECK (length(saved_by_file) = 32),
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    CHECK ((saved_by IS NULL) <> (saved_by_file IS NULL)),
    CHECK ((saved_by IS NULL) = (saved_by_name IS NULL))
) STRICT",
        indexes: &[(
            "runtime_binding_by_id",
            "CREATE UNIQUE INDEX runtime_binding_by_id ON runtime_binding (id)",
        )],
    },
    columns: &[
        "number",
        "id",
        "program_key",
        "equipment",
        "saved_utc_us",
        "saved_by",
        "saved_by_name",
        "saved_by_file",
        "digest",
    ],
    longest: MAX_WORD,
};

/// The inputs of each binding. The input passes a fault that the device reports only with a reason and one approver, and
/// without a pass there is neither.
pub(super) const INPUTS: Table = Table {
    shape: Shape {
        name: "runtime_binding_input",
        table: "\
CREATE TABLE runtime_binding_input (
    binding TEXT NOT NULL REFERENCES runtime_binding (id),
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    input TEXT NOT NULL,
    point TEXT NOT NULL,
    unit TEXT,
    scale TEXT CHECK (scale IN ('absolute', 'difference')),
    max_age_ns INTEGER CHECK (max_age_ns > 0),
    range_low REAL,
    range_high REAL,
    device_fault TEXT NOT NULL CHECK (device_fault IN ('hold', 'pass')),
    fault_reason TEXT CHECK (trim(fault_reason) <> ''),
    fault_approved_by TEXT,
    fault_approved_by_name TEXT,
    fault_approved_by_file BLOB CHECK (length(fault_approved_by_file) = 32),
    out_of_service TEXT NOT NULL CHECK (out_of_service IN ('hold', 'pass')),
    chosen_by TEXT,
    chosen_by_name TEXT,
    chosen_by_file BLOB CHECK (length(chosen_by_file) = 32),
    PRIMARY KEY (binding, ordinal),
    CHECK ((unit IS NULL) = (scale IS NULL)),
    CHECK ((range_low IS NULL) = (range_high IS NULL)),
    CHECK ((device_fault = 'pass') = (fault_reason IS NOT NULL)),
    CHECK ((device_fault = 'pass') = (fault_approved_by IS NOT NULL) + (fault_approved_by_file IS NOT NULL)),
    CHECK ((fault_approved_by IS NULL) = (fault_approved_by_name IS NULL)),
    CHECK ((chosen_by IS NULL) <> (chosen_by_file IS NULL)),
    CHECK ((chosen_by IS NULL) = (chosen_by_name IS NULL))
) STRICT, WITHOUT ROWID",
        indexes: &[],
    },
    columns: &[
        "binding",
        "ordinal",
        "input",
        "point",
        "unit",
        "scale",
        "max_age_ns",
        "range_low",
        "range_high",
        "device_fault",
        "fault_reason",
        "fault_approved_by",
        "fault_approved_by_name",
        "fault_approved_by_file",
        "out_of_service",
        "chosen_by",
        "chosen_by_name",
        "chosen_by_file",
    ],
    longest: MAX_WORD,
};

/// An input with its point, and who chose that.
#[derive(Clone, Debug, PartialEq)]
pub struct ChosenInput {
    /// The point, and what the input demands of it.
    pub binding: InputBinding,
    /// Who chose the point for the input.
    pub chosen_by: Author,
}

/// What a binding says: the program, the equipment, and each input with its point.
///
/// Only [`new`](Self::new) makes one, so a pass without a reason is in none, and nothing in it changes.
#[derive(Clone, Debug, PartialEq)]
pub struct BindingContent {
    program: ProgramKey,
    equipment: EquipmentId,
    /// In the order of their names.
    inputs: Vec<ChosenInput>,
}

impl BindingContent {
    /// The binding of the program revision `program` to `equipment` with these inputs, in any order.
    ///
    /// It holds each input against what can be stored and comes out as it went in. Whether it fits the program and the
    /// points is for [`FaultRule::bind`](crate::rule::FaultRule::bind) to say.
    ///
    /// # Errors
    ///
    /// [`NotABinding`], with the first thing that is wrong.
    pub fn new(
        program: ProgramKey,
        equipment: EquipmentId,
        inputs: impl IntoIterator<Item = ChosenInput>,
    ) -> Result<Self, NotABinding> {
        let mut inputs: Vec<_> = inputs.into_iter().take(MAX_INPUTS + 1).collect();
        if inputs.len() > MAX_INPUTS {
            return Err(NotABinding::TooManyInputs);
        }
        inputs.sort_by(|one, other| one.binding.input.cmp(&other.binding.input));
        for ChosenInput { binding, .. } in &inputs {
            let name = &binding.input;
            if !(1..=MAX_WORD).contains(&name.len()) || name.contains(is_unsafe) {
                return Err(NotABinding::Name);
            }
            if binding.max_age.is_some_and(|age| nanos(age).is_none()) {
                return Err(NotABinding::MaxAge(name.clone()));
            }
            if let Some(range) = &binding.range
                && !(range.start().is_finite() && range.end().is_finite() && !range.is_empty())
            {
                return Err(NotABinding::Range(name.clone()));
            }
            if let DeviceFault::Pass { reason, .. } = &binding.device_fault
                && (reason.is_cut() || !says_something(reason))
            {
                return Err(NotABinding::Reason(name.clone()));
            }
        }
        let mut twice = inputs.windows(2);
        if let Some(two) = twice.find(|two| two[0].binding.input == two[1].binding.input) {
            return Err(NotABinding::BoundTwice(two[0].binding.input.clone()));
        }
        Ok(Self {
            program,
            equipment,
            inputs,
        })
    }

    /// The key of the program revision.
    #[must_use]
    pub const fn program(&self) -> ProgramKey {
        self.program
    }

    /// The equipment that the program is about.
    #[must_use]
    pub const fn equipment(&self) -> EquipmentId {
        self.equipment
    }

    /// The inputs, in the order of their names.
    #[must_use]
    pub fn inputs(&self) -> &[ChosenInput] {
        &self.inputs
    }

    /// Whether both say the same, so that the second is no reason for a new binding. The program, the equipment, the point
    /// and every setting of each input count, a number to its last bit, and so does each reason.
    ///
    /// So does who approved or chose something. A person is the same one by their id, whatever they are called. Every node
    /// file is the same author, because an edit of another part of the file is no new decision, and no person is one.
    #[must_use]
    pub fn is_same_as(&self, other: &Self) -> bool {
        let said = |content: &Self| {
            let head = [
                blob(&digest_of(content.program)),
                content.equipment.to_string().into(),
            ];
            let inputs = content.rows(|author| match author {
                Author::Person { id, .. } => [id.to_string().into(), Sql::Null, Sql::Null],
                Author::NodeFile(_) => [Sql::Null, Sql::Null, Sql::Blob(Vec::new())],
            });
            digest(&head, &inputs)
        };
        said(self) == said(other)
    }

    /// The row of each input, without the binding that it is of.
    fn rows(&self, columns_of: fn(&Author) -> [Sql; 3]) -> Vec<Vec<Sql>> {
        let row = |(ordinal, ChosenInput { binding, chosen_by }): (i64, &ChosenInput)| {
            let unit = binding.unit.map(|unit| unit.unit.code().to_owned());
            let scale = binding.unit.map(|unit| scale_code(unit.scale).to_owned());
            let range = binding.range.as_ref();
            let (fault, reason, approver) = match &binding.device_fault {
                DeviceFault::Hold => (HOLD, None, [Sql::Null, Sql::Null, Sql::Null]),
                DeviceFault::Pass {
                    reason,
                    approved_by,
                } => (PASS, Some(reason.as_str()), columns_of(approved_by)),
            };
            let out_of_service = match binding.out_of_service {
                OutOfService::Hold => HOLD,
                OutOfService::Pass => PASS,
            };
            let mut row = vec![
                ordinal.into(),
                binding.input.clone().into(),
                binding.point.to_string().into(),
                unit.into(),
                scale.into(),
                binding.max_age.and_then(nanos).into(),
                range.map(|range| *range.start()).into(),
                range.map(|range| *range.end()).into(),
                fault.to_owned().into(),
                reason.map(str::to_owned).into(),
            ];
            row.extend(approver);
            row.push(out_of_service.to_owned().into());
            row.extend(columns_of(chosen_by));
            row
        };
        (1..).zip(&self.inputs).map(row).collect()
    }
}

/// A binding as it was saved.
#[derive(Clone, Debug, PartialEq)]
pub struct BindingRevision {
    /// Its id, for good.
    pub id: BindingId,
    /// What it says.
    pub content: BindingContent,
    /// Who saved it. For a node file it is the one that said this first.
    pub saved_by: Author,
    /// When it was saved, in microseconds since 1970 as [a stamp](kelva_base::journal::Stamp::at_utc_us) has them.
    pub saved_utc_us: i64,
}

/// What the one who saves a binding knows of the newest one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Previous {
    /// It was read, or there was none.
    Known,
    /// It could not be read. So nobody can say whether the new one says the same.
    Unreadable,
}

/// Saves a binding inside `change`, as the newest one. `id` was minted for this call.
///
/// It saves what it is given, also when the newest binding says the same: whoever wants no second one
/// [asks](BindingContent::is_same_as) before that. It reads no other binding, so one that is damaged is in nobody's way and
/// stays as it is.
///
/// # Errors
///
/// [`Refused`]. The change is to be given up then.
pub fn save(
    change: &Transaction<'_>,
    id: BindingId,
    content: &BindingContent,
    saved_by: &Author,
    previous: Previous,
    by: &By,
) -> Result<(), Refused> {
    let program = revision(change, content.program)?;
    let program = program.ok_or(Refused::NoRevision(content.program))?.program;
    if find(change, "id = ?", &id.to_string())?.is_some() {
        return Err(Refused::IdTaken(id.into()));
    }
    let mut head = vec![
        next_number(change)?.into(),
        id.to_string().into(),
        blob(&digest_of(content.program)),
        content.equipment.to_string().into(),
        by.stamp.at_utc_us().into(),
    ];
    head.extend(columns(saved_by));
    let inputs = content.rows(columns);
    let digest = digest(&head, &inputs);
    BINDINGS.insert(change, head.into_iter().chain([blob(&digest)]))?;
    for input in inputs {
        INPUTS.insert(change, [id.to_string().into()].into_iter().chain(input))?;
    }

    let stored = BindingStored {
        digest: digest.to_string(),
        equipment: content.equipment.to_string(),
        node_file: match saved_by {
            Author::NodeFile(file) => Some(file.to_string()),
            Author::Person { .. } => None,
        },
        previous_unreadable: previous == Previous::Unreadable,
        program_key: content.program.to_string(),
    };
    let others = vec![Subject::of(program.id), Subject::of(content.equipment)];
    by.append(change, id, others, stored)
}

/// The binding with this id, or `None` when there is none.
///
/// # Errors
///
/// [`Unreadable`], also when the program revision that it names is gone.
pub fn binding(
    moment: &Transaction<'_>,
    id: BindingId,
) -> Result<Option<BindingRevision>, Unreadable> {
    let row = find(moment, "id = ?", &id.to_string())?;
    let record = Record::Binding(id);
    row.map(|row| read(moment, row, record)).transpose()
}

/// The binding that was saved last, or `None` when none was.
///
/// # Errors
///
/// [`Unreadable`], also when the last one is gone: an older one is never given in its place.
pub fn newest_binding(moment: &Transaction<'_>) -> Result<Option<BindingRevision>, Unreadable> {
    let last = last_number(moment)?;
    match find(moment, "number >= ? ORDER BY number DESC", &last)? {
        None if last == 0 => Ok(None),
        None => Err(Unreadable::Gone(Record::NewestBinding)),
        Some(row) if row[0] != Sql::Integer(last) => {
            Err(Unreadable::Altered(Record::NewestBinding))
        }
        Some(row) => {
            let id = text_in(&row[1]).and_then(|id| id.parse().ok());
            let record = id.map_or(Record::NewestBinding, Record::Binding);
            read(moment, row, record).map(Some)
        }
    }
}

/// The first row that is so.
fn find(
    moment: &Transaction<'_>,
    which: &str,
    value: &dyn rusqlite::ToSql,
) -> Result<Option<Vec<Sql>>, Unreadable> {
    let rows = BINDINGS.rows(moment, &format!("WHERE {which}"), [value], 1);
    Ok(rows?.pop())
}

/// The number of the next binding: above all that there are, also when somebody has altered the highest that SQLite keeps.
fn next_number(change: &Transaction<'_>) -> Result<i64, Unreadable> {
    let last = match last_number(change) {
        Err(Unreadable::Altered(_)) => 0,
        last => last?,
    };
    let sql = "SELECT max(number) FROM runtime_binding";
    let highest = change.query_row(sql, [], |row| row.get::<_, Option<i64>>(0));
    let highest = highest.map_err(|error| BINDINGS.shape.why(change, error))?;
    let next = last.max(highest.unwrap_or(0)).checked_add(1);
    next.ok_or(Unreadable::Altered(Record::NewestBinding))
}

/// The highest number that a binding ever had, and 0 before the first.
fn last_number(moment: &Transaction<'_>) -> Result<i64, Unreadable> {
    // Anybody can write a text of any length there. It is not read.
    let sql = "\
SELECT iif(typeof(seq) = 'integer', seq, NULL) FROM sqlite_sequence WHERE name = 'runtime_binding'";
    let last = moment.query_row(sql, [], |row| row.get::<_, Option<i64>>(0));
    let last = last.optional();
    let last = last.map_err(|error| BINDINGS.shape.why(moment, error))?;
    let last = last.unwrap_or(Some(0)).filter(|last| *last >= 0);
    last.ok_or(Unreadable::Altered(Record::NewestBinding))
}

/// The binding with this row, when all of it is as it was saved.
fn read(
    moment: &Transaction<'_>,
    mut head: Vec<Sql>,
    record: Record,
) -> Result<BindingRevision, Unreadable> {
    let id = head[1].clone();
    // One more than there can be is enough to see that somebody has added some.
    let which = "WHERE binding = ? ORDER BY ordinal";
    let mut inputs = INPUTS.rows(moment, which, [id], MAX_INPUTS + 1)?;
    for input in &mut inputs {
        input.remove(0);
    }
    let whole = || {
        let stored = digest_in(&head.pop()?)?;
        if stored != digest(&head, &inputs) {
            return None;
        }
        let [_, id, program, equipment, at, person, name, file] =
            <[Sql; 8]>::try_from(head).ok()?;
        let program = ProgramKey::from_bytes(*digest_in(&program)?.as_bytes());
        let inputs = inputs.into_iter().map(input).collect::<Option<Vec<_>>>()?;
        Some(BindingRevision {
            id: parsed(&id)?,
            content: BindingContent::new(program, parsed(&equipment)?, inputs).ok()?,
            saved_by: author([person, name, file])?,
            saved_utc_us: integer(&at)?,
        })
    };
    let binding = whole().ok_or(Unreadable::Altered(record))?;
    let key = binding.content.program;
    let program = revision(moment, key)?;
    program.ok_or(Unreadable::Gone(Record::Revision(key)))?;
    Ok(binding)
}

/// The input with this row, without the binding that it is of.
fn input(row: Vec<Sql>) -> Option<ChosenInput> {
    let [
        _,
        input,
        point,
        unit,
        scale,
        max_age,
        low,
        high,
        fault,
        reason,
        approver,
        approver_name,
        approver_file,
        out_of_service,
        chooser,
        chooser_name,
        chooser_file,
    ] = <[Sql; 17]>::try_from(row).ok()?;
    let unit = match (text_in(&unit), text_in(&scale)) {
        (Some(unit), Some(scale)) => {
            let mut scales = [Scale::Absolute, Scale::Difference].into_iter();
            Some(PointUnit {
                unit: Unit::from_code(unit)?,
                scale: scales.find(|it| scale_code(*it) == scale)?,
            })
        }
        _ => None,
    };
    let range = match (low, high) {
        (Sql::Real(low), Sql::Real(high)) => Some(low..=high),
        _ => None,
    };
    let max_age = integer(&max_age).map(|age| Duration::from_nanos(age.unsigned_abs()));
    let device_fault = match text_in(&fault)? {
        HOLD => DeviceFault::Hold,
        PASS => DeviceFault::Pass {
            reason: FieldText::new(text_in(&reason)?),
            approved_by: author([approver, approver_name, approver_file])?,
        },
        _ => return None,
    };
    let out_of_service = match text_in(&out_of_service)? {
        HOLD => OutOfService::Hold,
        PASS => OutOfService::Pass,
        _ => return None,
    };
    Some(ChosenInput {
        binding: InputBinding {
            input: text_in(&input)?.to_owned(),
            point: parsed(&point)?,
            unit,
            max_age,
            range,
            device_fault,
            out_of_service,
        },
        chosen_by: author([chooser, chooser_name, chooser_file])?,
    })
}

const HOLD: &str = "hold";
const PASS: &str = "pass";

const fn scale_code(scale: Scale) -> &'static str {
    match scale {
        Scale::Absolute => "absolute",
        Scale::Difference => "difference",
    }
}

/// The digest of a binding: of its row and the rows of its inputs.
fn digest(head: &[Sql], inputs: &[Vec<Sql>]) -> Digest {
    BINDINGS.digest(head.iter().chain(inputs.iter().flatten()))
}

/// The three columns of an author: the id and the name of a person, or the digest of a node file.
fn columns(author: &Author) -> [Sql; 3] {
    match author {
        Author::Person { id, name } => [
            id.to_string().into(),
            name.as_str().to_owned().into(),
            Sql::Null,
        ],
        Author::NodeFile(file) => [Sql::Null, Sql::Null, blob(file)],
    }
}

fn author([person, name, file]: [Sql; 3]) -> Option<Author> {
    match (person, name) {
        (Sql::Null, Sql::Null) => digest_in(&file).map(Author::NodeFile),
        (person, name) => Some(Author::Person {
            id: parsed(&person)?,
            name: Name::new(text_in(&name)?).ok()?,
        }),
    }
}

fn parsed<T: FromStr>(value: &Sql) -> Option<T> {
    text_in(value)?.parse().ok()
}

/// The column holds 292 years. `None` for a longer time, and for none at all.
fn nanos(age: Duration) -> Option<i64> {
    i64::try_from(age.as_nanos()).ok().filter(|age| *age > 0)
}

/// Why something is no content of a binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotABinding {
    /// It has more than [`MAX_INPUTS`] inputs.
    TooManyInputs,
    /// The name of an input has not 1 to 256 bytes, or has a character that cannot be shown.
    Name,
    /// The input with this name is there twice.
    BoundTwice(String),
    /// The age limit of this input is zero, or more than 292 years.
    MaxAge(String),
    /// The range of this input is empty or has an end that is not a finite number.
    Range(String),
    /// The input passes a fault of the device, and the reason has no letter and no digit, or is only the beginning of one.
    Reason(String),
}

impl fmt::Display for NotABinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyInputs => write!(f, "a binding has at most {MAX_INPUTS} inputs"),
            Self::Name => write!(
                f,
                "the name of an input has 1 to {MAX_WORD} bytes and no character that cannot be shown"
            ),
            Self::BoundTwice(input) => write!(f, "the input {input:?} is bound more than once"),
            Self::MaxAge(input) => {
                write!(f, "the age limit of the input {input:?} cannot be stored")
            }
            Self::Range(input) => write!(
                f,
                "the range of the input {input:?} is not one of finite numbers"
            ),
            Self::Reason(input) => write!(
                f,
                "the input {input:?} passes a device fault without a whole reason"
            ),
        }
    }
}

impl Error for NotABinding {}
