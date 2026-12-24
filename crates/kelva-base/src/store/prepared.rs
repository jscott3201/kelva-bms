//! The change of a service, made before it is its turn.
//!
//! A service has no code of its own inside a transaction. It says beforehand what is to be stored, and the store does it
//! while it has the lock. So the time that the lock is held is that of the statements and of nothing else.

use rusqlite::types::Value;
use rusqlite::{Error, Transaction};

use super::{Shape, StoreError, is_of_the_statement};
use crate::journal::{self, Entry, NotAppended};

/// The most steps that a change of a service has, its condition included. Bulk work goes into changes of its own, one
/// chunk after the other, so that the others have a turn in between.
pub const MOST_STEPS: usize = 4_096;

/// The most bytes that the values and the entries of such a change have together.
pub const MOST_BYTES: usize = 4 * 1024 * 1024;

/// One statement with the values for its parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    sql: &'static str,
    values: Vec<(&'static str, Value)>,
}

impl Statement {
    /// `sql` is one statement that reads or changes rows. An `ATTACH` or a `PRAGMA` is none: what it does stays on the
    /// connection when the change is over, also when it is not stored. A [guard](super::ServiceWriter#the-guard) says which
    /// ones take too long in one step. One that changes several rows should have none that can be refused, because what it
    /// has written until then [nobody counts](super::INTO_THE_LOG#what-it-misses).
    ///
    /// Each of its parameters has a name, such as `:rule`, and one value here, and no value is for
    /// a parameter that it does not have. A change with another one is [not stored](super::ChangeError::NotStored).
    ///
    /// When it gives a row back, as `RETURNING sequence` does, the first column of the first one is the
    /// [number](Done::Stored) of what it stored.
    #[must_use]
    pub const fn new(sql: &'static str, values: Vec<(&'static str, Value)>) -> Self {
        Self { sql, values }
    }

    fn bytes(&self) -> usize {
        let bytes = |value: &Value| match value {
            Value::Null | Value::Integer(_) | Value::Real(_) => size_of::<i64>(),
            Value::Text(text) => text.len(),
            Value::Blob(blob) => blob.len(),
        };
        self.values.iter().map(|(_, value)| bytes(value)).sum()
    }

    /// Runs it to its end, and gives the number that it gives back.
    fn run(&self, change: &Transaction<'_>) -> rusqlite::Result<Option<u64>> {
        let mut statement = change.prepare(self.sql)?;
        self.bind(&mut statement)?;
        let mut rows = statement.raw_query();
        let first = match rows.next()? {
            Some(row) => row.get::<_, Option<i64>>(0)?,
            None => None,
        };
        while rows.next()?.is_some() {}
        Ok(first.map(i64::unsigned_abs))
    }

    fn bind(&self, statement: &mut rusqlite::Statement<'_>) -> rusqlite::Result<()> {
        let count = statement.parameter_count();
        if count != self.values.len() {
            return Err(Error::InvalidParameterCount(self.values.len(), count));
        }
        // There are as many values as parameters, so when each parameter finds its own none is left over.
        for index in 1..=count {
            let name = statement.parameter_name(index).unwrap_or("?").to_owned();
            let value = self.values.iter().find(|(of, _)| *of == name);
            let (_, value) = value.ok_or(Error::InvalidParameterName(name))?;
            statement.raw_bind_parameter(index, value)?;
        }
        Ok(())
    }
}

/// One thing that a change of a service does.
#[derive(Clone, Debug)]
pub enum Step {
    /// Runs a statement on the tables of the service.
    Run(Statement),
    /// [Appends](journal::append) an entry to the journal of the node.
    Append(Entry),
    /// Appends the entry of an act that [went ahead](journal::append_late) before it could be stored.
    AppendLate(Entry),
}

impl Step {
    fn bytes(&self) -> usize {
        match self {
            Self::Run(statement) => statement.bytes(),
            Self::Append(entry) | Self::AppendLate(entry) => entry.bytes(),
        }
    }
}

/// Everything that one change of a service is to store. It is stored as a whole or not at all, by
/// [`ServiceWriter::change`](super::ServiceWriter::change), and can be tried again as it is.
#[derive(Clone, Debug)]
pub struct Prepared {
    condition: Option<Statement>,
    steps: Vec<Step>,
}

/// What came of a change of a service that has no error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// It is stored. This is the number of what its last step stored, or its condition when it has no steps: that of an
    /// entry, or the one that a statement [gave back](Statement::new). `None` when that statement gave nothing.
    Stored(Option<u64>),
    /// Its condition changed no row, so nothing else was done.
    AlreadyThere,
}

impl Prepared {
    /// A change that does `steps` in this order.
    ///
    /// With a `condition` that statement comes first. When it changes no row, none of the steps is done, and the answer is
    /// [`Done::AlreadyThere`]. So a second try after [`NotKnown`](super::ChangeError::NotKnown) stores nothing twice when
    /// the condition is one that the first try has made false, such as an `INSERT ... WHERE NOT EXISTS ...`.
    ///
    /// # Errors
    ///
    /// [`StoreError::TooMuch`] past [`MOST_STEPS`] or [`MOST_BYTES`].
    pub fn of(condition: Option<Statement>, steps: Vec<Step>) -> Result<Self, StoreError> {
        let count = steps.len() + usize::from(condition.is_some());
        let bytes = condition.iter().map(Statement::bytes);
        let bytes: usize = bytes.chain(steps.iter().map(Step::bytes)).sum();
        if count > MOST_STEPS || bytes > MOST_BYTES {
            return Err(StoreError::TooMuch);
        }
        Ok(Self { condition, steps })
    }

    /// Does everything inside `change`. `look` is asked before each statement and says whether there is time for it.
    /// `shapes` are the tables of the service.
    pub(super) fn run(
        &self,
        change: &Transaction<'_>,
        shapes: &[Shape],
        look: &dyn Fn() -> Result<(), StoreError>,
    ) -> Result<Done, NotAppended> {
        let run = |statement: &Statement| {
            look()?;
            let stored = statement.run(change);
            stored.map_err(|error| why(shapes, change, error))
        };
        let mut number = None;
        if let Some(condition) = &self.condition {
            let before = change.total_changes();
            number = run(condition)?;
            if change.total_changes() == before {
                return Ok(Done::AlreadyThere);
            }
        }
        for step in &self.steps {
            number = match step {
                Step::Run(statement) => run(statement)?,
                Step::Append(entry) => Some(journal::write(change, entry, false, look)?),
                Step::AppendLate(entry) => Some(journal::write(change, entry, true, look)?),
            };
        }
        Ok(Done::Stored(number))
    }
}

/// Why a statement on one of these tables failed, as [`Shape::why`] says it for one of them.
fn why(shapes: &[Shape], change: &Transaction<'_>, error: Error) -> StoreError {
    let is_altered = |shape: &&Shape| shape.is_altered(change);
    if is_of_the_statement(&error)
        && let Some(altered) = shapes.iter().find(is_altered)
    {
        return StoreError::OtherShape(altered.name);
    }
    error.into()
}
