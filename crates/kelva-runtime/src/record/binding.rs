//! The bindings: which point feeds which input of a program on one piece of equipment, what each input demands of it, and
//! who decided that.

use std::error::Error;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use kelva_base::digest::Digest;
use kelva_base::id::{BindingId, EquipmentId};
use kelva_base::journal::{Name, Subject, Who};
use kelva_base::store::{Reader, Shape, StoreError};
use kelva_base::text::is_unsafe;
use kelva_points::point::{PointUnit, Scale, Unit};
use kelva_points::text::FieldText;
use rusqlite::Transaction;
use rusqlite::types::Value as Sql;

use super::program::revision;
use super::{By, Record, Refused, Unreadable, digest_of};
use crate::author::Author;
use crate::binding::{DeviceFault, InputBinding, NotConvertible, OutOfService, says_something};
use crate::journal::BindingStored;
use crate::row::{Table, blob, digest_in, integer, text_in};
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
/// without a pass there is neither. The unit of the point and that of the program are both there or neither is, and the
/// range is in that of the program.
pub(super) const INPUTS: Table = Table {
    shape: Shape {
        name: "runtime_binding_input",
        table: "\
CREATE TABLE runtime_binding_input (
    binding TEXT NOT NULL REFERENCES runtime_binding (id),
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    input TEXT NOT NULL,
    point TEXT NOT NULL,
    point_unit TEXT,
    point_scale TEXT CHECK (point_scale IN ('absolute', 'difference')),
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
    CHECK ((point_unit IS NULL) + (point_scale IS NULL) + (unit IS NULL) + (scale IS NULL) IN (0, 4)),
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
        "point_unit",
        "point_scale",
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
            if let Err(why) = binding.conversion() {
                return Err(NotABinding::Units(name.clone(), why));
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

    /// Whether both say the same, as [`save_if_new`] has it.
    pub(super) fn is_same_as(&self, other: &Self) -> bool {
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
        let row = |(ordinal, input): (i64, &ChosenInput)| {
            // Each by its name, so that nobody forgets a new one here.
            let ChosenInput { binding, chosen_by } = input;
            let InputBinding {
                input,
                point,
                point_unit,
                unit,
                max_age,
                range,
                device_fault,
                out_of_service,
            } = binding;
            let unit_of = |it: &Option<PointUnit>| it.map(|it| it.unit.code().to_owned()).into();
            let scale_of = |it: &Option<PointUnit>| it.map(|it| it.scale.code().to_owned()).into();
            let range = range.as_ref();
            let (fault, reason, approver) = match device_fault {
                DeviceFault::Hold => (HOLD, None, [Sql::Null, Sql::Null, Sql::Null]),
                DeviceFault::Pass {
                    reason,
                    approved_by,
                } => (PASS, Some(reason.as_str()), columns_of(approved_by)),
            };
            let out_of_service = match out_of_service {
                OutOfService::Hold => HOLD,
                OutOfService::Pass => PASS,
            };
            let mut row = vec![
                ordinal.into(),
                input.clone().into(),
                point.to_string().into(),
                unit_of(point_unit),
                scale_of(point_unit),
                unit_of(unit),
                scale_of(unit),
                max_age.and_then(nanos).into(),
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

/// The newest binding, as [`read`](Self::read) found it. It is good for one [`save_if_new`], so nothing copies it.
#[derive(Debug, PartialEq)]
pub struct Newest {
    found: Found,
    /// The number that the next binding gets, which tells whether one was saved since then. `None` when it could not be read,
    /// so that nobody can tell, and when there is none left.
    next: Option<i64>,
}

/// What there is of the newest binding.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// No binding was ever saved.
    Nothing,
    /// This one.
    This(Box<BindingRevision>),
    /// There was one that cannot be read, for this reason.
    Unreadable(Unreadable),
}

impl Newest {
    /// Reads the binding that was saved last, whatever its program and its equipment are. So once a node has more than one
    /// binding at a time (AIO-203, AIO-208), whoever stores them has to look for the newest of each equipment instead.
    ///
    /// `reader` is of whoever [opened](kelva_base::store::open_to_read) it, and this comes before the change that
    /// [stores](save_if_new) the next one: SQLite takes nothing more in a change that has met a page which is malformed. For the
    /// same reason no error comes out of here. Whatever keeps the binding from being read, also the disk, is
    /// [`Found::Unreadable`].
    ///
    /// It does not look at the program that the binding names.
    ///
    /// The newest is the one with the highest number, and SQLite counts these numbers. When that count is another one, the
    /// newest binding is gone or somebody has altered the count, and it is unreadable too. When the newest is gone and
    /// somebody has set the count back to the one before it, nobody notices, and that one comes out. Nobody notices either
    /// when all bindings are gone and the count with them.
    ///
    /// SQLite looks for the highest number where it belongs in the order of the rows. When a flipped bit has put a row out of
    /// that order, it can find another number. So in rare cases each start saves another binding, or every start is refused.
    /// Nothing here can tell, but SQLite's own check of the file, `PRAGMA integrity_check`, does.
    #[must_use]
    pub fn read(reader: &Reader) -> Self {
        let mut next = None;
        let found = reader.read(|moment| {
            let numbers = Numbers::read(moment)?;
            next = numbers.next();
            numbers.newest(moment)
        });
        let found = found.unwrap_or_else(Found::Unreadable);
        Self { found, next }
    }

    /// What there is of it.
    #[must_use]
    pub const fn found(&self) -> &Found {
        &self.found
    }

    /// It, when it says the same as `content`. [`save_if_new`] saves nothing then, and says what is the same. `None` as well
    /// when there is none or when it cannot be read.
    #[must_use]
    pub fn that_says(&self, content: &BindingContent) -> Option<&BindingRevision> {
        match &self.found {
            Found::This(newest) if newest.content.is_same_as(content) => Some(newest),
            Found::Nothing | Found::This(_) | Found::Unreadable(_) => None,
        }
    }
}

/// The binding that counts after [`save_if_new`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InForce {
    /// Its id.
    pub id: BindingId,
    /// Whether it was saved just now.
    pub is_new: bool,
}

/// Brings a binding into the node store inside `change`, and says which one counts from now on: the `newest` when that says
/// the same, or else a new one with the id `fresh`, which was minted for this call.
///
/// Two say the same when the program, the equipment, the point and every setting of each input are the same, a number to its
/// last bit, and so are each reason and who approved or chose something. A person is the same one by their id, whatever they
/// are called. Every node file is the same author, because an edit of another part of the file is no new decision, and no
/// person is one.
///
/// When the newest cannot be read, nobody knows whether it says the same. So there is a new one, whose entry in the journal
/// says why, and the damaged one stays as it is.
///
/// Whoever acts by `by` has saved it: a person, or the node with the digest of the node file that says this.
///
/// # Errors
///
/// [`Refused`]. The change is to be given up then. It is [`Refused::Unreadable`] only when that is about the program.
///
/// When somebody has saved a binding since `newest` was read, it is [`Refused::NotTheNewest`]. That goes unnoticed when the
/// number of the newest could not be read then, because there is nothing to compare.
///
/// With a binding that has the highest number of all there is no room for another one, which is [`Refused::NoNumberLeft`]:
/// only somebody who alters the file can give it that number. One with the number below that is replaced once, and the
/// first content after it that differs is refused.
pub fn save_if_new(
    change: &Transaction<'_>,
    newest: Newest,
    content: &BindingContent,
    node_file: Option<Digest>,
    fresh: BindingId,
    by: &By,
) -> Result<InForce, Refused> {
    let saved_by = match (&by.actor.who, node_file) {
        (Who::Person { id, name }, None) => Author::Person {
            id: *id,
            name: name.clone(),
        },
        (Who::Service { .. }, Some(file)) => Author::NodeFile(file),
        _ => return Err(Refused::NoAuthor),
    };
    let next = Numbers::read(change)?.next();
    if newest.next.is_some() && newest.next != next {
        return Err(Refused::NotTheNewest);
    }
    if let Some(same) = newest.that_says(content) {
        return Ok(InForce {
            id: same.id,
            is_new: false,
        });
    }
    let previous_unreadable = matches!(newest.found, Found::Unreadable(_));
    let program = revision(change, content.program)?;
    let program = program.ok_or(Refused::NoRevision(content.program))?.program;
    if find(change, "id = ?", &fresh.to_string())?.is_some() {
        return Err(Refused::IdTaken(fresh.into()));
    }
    let number = next.ok_or(Refused::NoNumberLeft)?;
    let mut head = vec![
        number.into(),
        fresh.to_string().into(),
        blob(&digest_of(content.program)),
        content.equipment.to_string().into(),
        by.stamp.at_utc_us().into(),
    ];
    head.extend(columns(&saved_by));
    let inputs = content.rows(columns);
    let digest = digest(&head, &inputs);
    BINDINGS.insert(change, head.into_iter().chain([blob(&digest)]))?;
    for input in inputs {
        INPUTS.insert(change, [fresh.to_string().into()].into_iter().chain(input))?;
    }
    // SQLite never lowers it by itself. One that somebody has altered would make each later binding unreadable.
    let counted = "UPDATE sqlite_sequence SET seq = ? WHERE name = 'runtime_binding'";
    let counted = change.execute(counted, [number]);
    counted.map_err(|error| BINDINGS.shape.why(change, error))?;

    let stored = BindingStored {
        digest: digest.to_string(),
        equipment: content.equipment.to_string(),
        node_file: node_file.map(|file| file.to_string()),
        previous_unreadable,
        program_key: content.program.to_string(),
    };
    let others = vec![Subject::of(program.id), Subject::of(content.equipment)];
    by.append(change, fresh, others, stored)?;
    Ok(InForce {
        id: fresh,
        is_new: true,
    })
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
    let Some(row) = find(moment, "id = ?", &id.to_string())? else {
        return Ok(None);
    };
    let binding = read(moment, row, Record::Binding(id))?;
    let key = binding.content.program;
    revision(moment, key)?.ok_or(Unreadable::Gone(Record::Revision(key)))?;
    Ok(Some(binding))
}

/// The first row that is so.
fn find(
    moment: &Transaction<'_>,
    which: &str,
    value: &dyn rusqlite::ToSql,
) -> Result<Option<Vec<Sql>>, StoreError> {
    let rows = BINDINGS.rows(moment, &format!("WHERE {which}"), [value], 1);
    Ok(rows?.pop())
}

/// What there is of the numbers of the bindings.
struct Numbers {
    /// The highest that there ever was, as SQLite has counted. -1 when what is there is no whole number.
    counted: i64,
    /// The highest that there is. `None` without a binding.
    highest: Option<i64>,
}

impl Numbers {
    fn read(moment: &Transaction<'_>) -> Result<Self, StoreError> {
        // Anybody can write a text of any length into the first. It is not read.
        let sql = "\
SELECT (SELECT iif(typeof(seq) = 'integer', seq, -1) FROM sqlite_sequence WHERE name = 'runtime_binding'),
    (SELECT max(number) FROM runtime_binding)";
        let numbers = moment.query_row(sql, [], |row| {
            Ok(Self {
                counted: row.get::<_, Option<_>>(0)?.unwrap_or(0),
                highest: row.get(1)?,
            })
        });
        numbers.map_err(|error| BINDINGS.shape.why(moment, error))
    }

    /// The number of the next binding, above all that there are and that there ever were. `None` when there is none left.
    fn next(&self) -> Option<i64> {
        // No node ever counts so far. A count above it is altered, and would leave too few numbers.
        let counted = Some(self.counted).filter(|counted| *counted < i64::MAX / 2);
        let highest = counted.max(self.highest).unwrap_or(0).max(0);
        highest.checked_add(1)
    }

    fn newest(&self, moment: &Transaction<'_>) -> Result<Found, Unreadable> {
        let newest = Record::NewestBinding;
        let row = match (self.counted, self.highest) {
            (0, None) => return Ok(Found::Nothing),
            (counted, highest) if highest < Some(counted) => return Err(Unreadable::Gone(newest)),
            (counted, highest) if highest > Some(counted) => None,
            (counted, _) => find(moment, "number = ?", &counted)?,
        };
        let row = row.ok_or(Unreadable::Altered(newest))?;
        let id = text_in(&row[1]).and_then(|id| id.parse().ok());
        let record = id.map_or(Record::NewestBinding, Record::Binding);
        Ok(Found::This(Box::new(read(moment, row, record)?)))
    }
}

/// The rows of the inputs of the binding with this id, in their order. One more than there can be is enough to see that
/// somebody has added some.
pub(super) fn inputs_of(moment: &Transaction<'_>, id: Sql) -> Result<Vec<Vec<Sql>>, StoreError> {
    let which = "WHERE binding = ? ORDER BY ordinal";
    INPUTS.rows(moment, which, [id], MAX_INPUTS + 1)
}

/// The binding with this row, when all of it is as it was saved.
fn read(
    moment: &Transaction<'_>,
    mut head: Vec<Sql>,
    record: Record,
) -> Result<BindingRevision, Unreadable> {
    let mut inputs = inputs_of(moment, head[1].clone())?;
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
    whole().ok_or(Unreadable::Altered(record))
}

/// The unit in these two columns, and `Some(None)` when both are empty. `None` when it is not all there.
fn unit_in(unit: &Sql, scale: &Sql) -> Option<Option<PointUnit>> {
    if let (Sql::Null, Sql::Null) = (unit, scale) {
        return Some(None);
    }
    Some(Some(PointUnit {
        unit: Unit::from_code(text_in(unit)?)?,
        scale: Scale::from_code(text_in(scale)?)?,
    }))
}

/// The input with this row, without the binding that it is of.
fn input(row: Vec<Sql>) -> Option<ChosenInput> {
    let [
        _,
        input,
        point,
        point_unit,
        point_scale,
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
    ] = <[Sql; 19]>::try_from(row).ok()?;
    let range = match (low, high) {
        (Sql::Null, Sql::Null) => None,
        (Sql::Real(low), Sql::Real(high)) => Some(low..=high),
        _ => return None,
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
            point_unit: unit_in(&point_unit, &point_scale)?,
            unit: unit_in(&unit, &scale)?,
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

/// The digest of a binding: of its row and the rows of its inputs.
pub(super) fn digest(head: &[Sql], inputs: &[Vec<Sql>]) -> Digest {
    BINDINGS.digest(head.iter().chain(inputs.iter().flatten()))
}

/// The three columns of an author: the id and the name of a person, or the digest of a node file.
fn columns(author: &Author) -> [Sql; 3] {
    match author {
        Author::Person { id, name } => [
            id.to_string().into(),
            name.reveal_personal().to_owned().into(),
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
    /// The two units of this input name no conversion.
    Units(String, NotConvertible),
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
            Self::Units(input, why) => write!(f, "the input {input:?}: {why}"),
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
