//! A typed table that says what the head of the site revisions says.
//!
//! A revision keeps its sections as documents. A table beside it has the rows of one section once more, each in columns of
//! its own, so that a read can look one up and join it. The head stays the source. What it has for a [`Table`] are the
//! [`Wanted`] rows, and the table follows them by difference, in two steps:
//!
//! 1. [`Wanted::compare`] reads the table, before the turn of the change. Each of its readings has at most 1,000 rows, so that
//!    none is open for long.
//! 2. [`Difference::apply`] writes what differs and nothing else, inside the caller's [change](Writer::change). When nothing
//!    differs, it writes nothing.
//!
//! # Between the two
//!
//! Somebody else can write to the table after the comparison. Each statement of the change touches exactly one row, or the
//! answer is [`NotFollowed::CameBetween`]: the caller stores nothing then, compares again, and decides how often.
//!
//! That finds another one only at the rows that the change needs. One that was equal, and that somebody changed or took away
//! since, has no statement. So whoever publishes moves the head in the same change. The caller reads the number of the head
//! before the comparison, and looks in the change whether it is still the same one: each reading of a comparison is of its own
//! moment. Any other writer of the table keeps to rows that are [not to be changed here](Table::only), or to columns that are
//! [not named here](Table::columns).
//!
//! # As they are stored
//!
//! Values are compared as SQLite has them and never as what they mean. So a word of no list, a text that is not UTF-8 or a
//! value of another type is a difference like any other, and the row is put right. But -0.0 and 0.0 are equal. And a word of no
//! list in the column of [`only`](Table::only) is not put right, because that row belongs to somebody else.
//!
//! Rows are found by the index over their ids, and one flipped bit in the file can make an entry of it say another id than its
//! row. Such a row is [refused](NotFollowed::WrongId), and so is one without a text as its id. A row that the index has lost
//! altogether is not seen here. When it is wanted, it is added a second time: the change is stored, and the table has two rows
//! with one id. Damage in the head of a page of the table can go unseen here too, and only SQLite's own check of the file finds
//! it.
//!
//! One flipped bit is also enough to make a text a blob. SQLite checks the types of the whole row whenever it writes to
//! one, also in the columns that the statement does not name. A wanted row is put right all the same, because its statement
//! writes each of the [columns](Table::columns), and one that is to be [deleted](Gone::Deleted) is deleted. But one that is to
//! be [retired](Gone::Retired) is [refused](NotFollowed::NotRetired): nothing here mends or deletes such a row by itself.
//!
//! Two kinds of damage cannot be put right here at all. A text made a blob in a column that is not named here stays in a wanted
//! row: the row is refused with an error of the store when the head changes it, and otherwise nothing differs and the damage
//! stays unseen. And in a column with an index, a flipped bit keeps SQLite from finding the entry of the row in the index. So
//! it refuses to put the row right or to delete it, as a damaged table, and retires it unless a text was made a blob.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::error::Error;
use std::fmt;

use rusqlite::types::{Value, ValueRef};
use rusqlite::{Transaction, ffi, params_from_iter};

use super::{Shape, StoreError, Writer, bounded};

/// The most rows of one reading. With them it is open for less than the 50 ms that a read transaction may take
/// (`docs/design/data-and-service-patterns.md`, "One writer per crate, short transactions").
const STEP: usize = 1_000;

/// A table that follows the head, and what of it is to be changed here.
#[derive(Clone, Copy, Debug)]
pub struct Table {
    /// The table. None of `kelva-base` and none of SQLite: nothing changes or deletes an entry of the journal. This name, and
    /// that of each column below, has only lower-case letters, digits and `_`, and begins with a letter.
    pub shape: Shape,
    /// The column with the id, which is `TEXT NOT NULL`, has no collation of its own, and has a unique index for itself. The
    /// table is none `WITHOUT ROWID`.
    pub id: &'static str,
    /// The columns that a publish writes, each at the place that its value has in a [wanted](Wanted::of) row. The other three
    /// are none of them. A column of the table that nobody names here is never written, so a new row has its default there.
    pub columns: &'static [&'static str],
    /// A column and the word that it has in every row that is to be changed here. A row with anything else in it, also a word
    /// of no list, belongs to somebody else and is left as it is. `None` when all rows are to be changed here.
    pub only: Option<(&'static str, &'static str)>,
    /// What becomes of a row that is not wanted.
    pub gone: Gone,
}

/// What becomes of a row that is not wanted any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// It is deleted. For a table to which nothing refers, when the older revisions keep what the row said.
    Deleted,
    /// It stays with all that it says, and this column has the number of the revision that took it away. The column is
    /// `INTEGER`, and NULL in every other row. A row that is wanted again is the same one.
    Retired(&'static str),
}

/// What is done to a row, in the order in which a change does it. In a table that deletes, what goes makes room for what comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// It is not wanted, and is deleted or retired.
    TakenAway,
    /// It says something else than is wanted.
    Changed,
    /// It is retired and wanted again. Whether it says something else too is not told apart.
    BroughtBack,
    /// It is not there.
    Added,
}

impl Table {
    /// Refuses a description that cannot be followed.
    fn check(&self) -> Result<(), Misuse> {
        let name = self.shape.name;
        let others = [Some(self.id), self.only.map(|(column, _)| column)];
        let others = others.into_iter().chain([self.retired()]).flatten();
        let columns: Vec<_> = others.chain(self.columns.iter().copied()).collect();
        // SQL has no case, and a name with a dot or a quotation mark could lead to a table that the next check refuses.
        let mut names = [name].into_iter().chain(columns.iter().copied());
        if let Some(wrong) = names.find(|name| !is_plain(name)) {
            return Err(Misuse::NotPlain(wrong));
        }
        if name.starts_with("base_") || name.starts_with("sqlite_") {
            return Err(Misuse::OfTheStore(name));
        }
        // Without it two rows can have one id, and a comparison that goes by the id can pass over one of them.
        let by_id = format!(" ON {name} ({})", self.id);
        let is_by_id = |index: &str| index.starts_with("CREATE UNIQUE ") && index.ends_with(&by_id);
        if !self.shape.indexes.iter().any(|(_, index)| is_by_id(index)) {
            return Err(Misuse::NoIndexById(name));
        }
        if self.columns.is_empty() {
            return Err(Misuse::NoColumn(name));
        }
        for (place, column) in columns.iter().enumerate() {
            if columns[..place].contains(column) {
                return Err(Misuse::ColumnTwice(column));
            }
        }
        Ok(())
    }

    fn retired(&self) -> Option<&'static str> {
        match self.gone {
            Gone::Deleted => None,
            Gone::Retired(column) => Some(column),
        }
    }

    /// The statement of one reading, which goes on after an id or begins: the id, the one that the row itself has, the column
    /// of [`only`](Self::only), the one of a retired row and then the others.
    fn read(&self, goes_on: bool) -> String {
        let (name, id) = (self.shape.name, self.id);
        let only = self.only.map_or("NULL", |(column, _)| column);
        let retired = self.retired().unwrap_or("NULL");
        let columns = self.columns.join(", ");
        // The first reading has no condition, so that it also finds a row with NULL as its id.
        let after = goes_on.then(|| format!("WHERE {id} > ? "));
        let after = after.unwrap_or_default();
        // SQLite takes the id from the index, and looks up the row for this one. No plain name begins as these two do.
        let own =
            format!("(SELECT _own.{id} FROM {name} AS _own WHERE _own._rowid_ = {name}._rowid_)");
        format!(
            "SELECT {id}, {own}, {only}, {retired}, {columns} FROM {name} {after}ORDER BY {id} LIMIT {STEP}"
        )
    }

    /// The statement that does this to one row. Its parameters are what it writes, the id, the word of
    /// [`only`](Self::only) if there is one, and for a new row the id again.
    fn write(&self, what: What) -> String {
        let (name, id) = (self.shape.name, self.id);
        let only = self.only.map(|(column, _)| column);
        let and_only = only.map_or_else(String::new, |column| format!(" AND {column} = ?"));
        let row = format!("{id} = ?{and_only}");
        let (sets, row) = match (what, self.gone) {
            (What::Added, _) => {
                let columns = self.columns.iter().copied();
                let into: Vec<_> = columns.chain([id]).chain(only).collect();
                let values = vec!["?"; into.len()].join(", ");
                let into = into.join(", ");
                // A row that somebody else has added is no error of SQLite, and any other rule that is broken is one.
                return format!(
                    "INSERT INTO {name} ({into}) SELECT {values} WHERE NOT EXISTS (SELECT 1 FROM {name} WHERE {id} = ?)"
                );
            }
            (What::TakenAway, Gone::Deleted) => return format!("DELETE FROM {name} WHERE {row}"),
            // One that is retired by now keeps its number.
            (What::TakenAway, Gone::Retired(column)) => {
                let is_not_yet = format!("{row} AND typeof({column}) <> 'integer'");
                (format!("{column} = ?"), is_not_yet)
            }
            (What::Changed | What::BroughtBack, _) => {
                let sets = self.columns.iter().map(|column| format!("{column} = ?"));
                let back = self.retired().map(|column| format!("{column} = NULL"));
                (sets.chain(back).collect::<Vec<_>>().join(", "), row)
            }
        };
        format!("UPDATE {name} SET {sets} WHERE {row}")
    }
}

/// Whether a name has only lower-case letters, digits and `_`, and begins with a letter.
fn is_plain(name: &str) -> bool {
    let is_one = |ch: char| matches!(ch, 'a'..='z' | '0'..='9' | '_');
    name.starts_with(|ch: char| ch.is_ascii_lowercase()) && name.chars().all(is_one)
}

/// The rows that the head has for a [`Table`], by their ids.
pub struct Wanted {
    table: Table,
    rows: BTreeMap<String, Vec<Value>>,
}

impl Wanted {
    /// Each row is an id and one value for each of the [columns](Table::columns), in their order.
    ///
    /// Give each value in the type of its column. SQLite stores some others as something else and says nothing, and then the
    /// same row differs at every comparison: a number in a `TEXT` column, 3.0 or the text `7` in an `INTEGER` column, and an
    /// integer or the text `7` in a `REAL` column.
    ///
    /// # Errors
    ///
    /// [`Misuse`] when the table or a row is not one that can be followed. Nothing was read or written then.
    pub fn of(
        table: Table,
        rows: impl IntoIterator<Item = (String, Vec<Value>)>,
    ) -> Result<Self, Misuse> {
        table.check()?;
        let mut wanted = BTreeMap::new();
        for (id, values) in rows {
            if values.len() != table.columns.len() {
                return Err(Misuse::WrongCount(id));
            }
            // SQLite keeps NULL in its place.
            let is_none = |value: &Value| matches!(value, Value::Real(number) if number.is_nan());
            if values.iter().any(is_none) {
                return Err(Misuse::NotANumber(id));
            }
            match wanted.entry(id) {
                Entry::Vacant(free) => free.insert(values),
                Entry::Occupied(there) => return Err(Misuse::WantedTwice(there.key().clone())),
            };
        }
        let rows = wanted;
        Ok(Self { table, rows })
    }

    /// Reads the whole table and says what is to be done so that it has these rows. It changes nothing.
    ///
    /// Each reading has at most 1,000 rows and is a transaction of its own. So make it outside of a change, and
    /// [apply](Difference::apply) what it gives in one.
    ///
    /// # Errors
    ///
    /// [`NotFollowed::Taken`], [`NotFollowed::WrongId`] and [`NotFollowed::Store`].
    pub fn compare(&self, writer: &mut Writer) -> Result<Difference<'_>, NotFollowed> {
        let ids = self.rows.iter();
        let mut walk = Walk {
            wanted: self,
            missing: ids.map(|(id, row)| (id.as_bytes(), &row[..])).collect(),
            last: None,
            table_was_empty: true,
            rows: Vec::new(),
            taken: Vec::new(),
        };
        while writer.read(|moment| walk.goes_on(moment))? {}
        if !walk.taken.is_empty() {
            return Err(NotFollowed::Taken(walk.taken));
        }
        let mut rows = walk.rows;
        rows.extend(walk.missing.into_iter().map(|(id, values)| Differs {
            what: What::Added,
            id: id.to_owned(),
            values,
        }));
        Ok(Difference {
            table: &self.table,
            table_was_empty: walk.table_was_empty,
            rows,
        })
    }
}

/// A comparison under way.
struct Walk<'a> {
    wanted: &'a Wanted,
    /// The wanted rows that it has not met yet.
    missing: BTreeMap<&'a [u8], &'a [Value]>,
    /// The id of the last row that it has read.
    last: Option<Vec<u8>>,
    table_was_empty: bool,
    rows: Vec<Differs<'a>>,
    taken: Vec<String>,
}

/// A row that is to be written.
struct Differs<'a> {
    what: What,
    /// As it is stored, which can be no text when somebody has altered it.
    id: Vec<u8>,
    /// What is wanted in its columns. Nothing for one that is taken away.
    values: &'a [Value],
}

impl Walk<'_> {
    /// Makes the next reading. False when it was the last one.
    fn goes_on(&mut self, moment: &Transaction<'_>) -> Result<bool, NotFollowed> {
        let table = &self.wanted.table;
        let why = |error| table.shape.why(moment, error);
        let after = self.last.take();
        let statement = moment.prepare(&table.read(after.is_some()));
        let mut statement = statement.map_err(why)?;
        let after = after.as_deref().map(ValueRef::Text);
        let mut rows = statement.query(params_from_iter(after)).map_err(why)?;
        let mut count = 0;
        while let Some(row) = rows.next().map_err(why)? {
            count += 1;
            self.table_was_empty = false;
            let at = |place| row.get_ref(place).map_err(why);
            let id = match (at(0)?, at(1)?) {
                (ValueRef::Text(id), own) if own == ValueRef::Text(id) => id,
                _ => return Err(NotFollowed::WrongId(table.shape.name)),
            };
            self.last = Some(id.to_owned());
            let wanted = self.missing.remove(id);
            let (only, retired) = (at(2)?, at(3)?);
            let is_word = |(_, word): (_, &str)| only == ValueRef::Text(word.as_bytes());
            if !table.only.is_none_or(is_word) {
                if wanted.is_some() {
                    self.taken.push(String::from_utf8_lossy(id).into_owned());
                }
                continue;
            }
            let what = match wanted {
                Some(_) if retired != ValueRef::Null => Some(What::BroughtBack),
                Some(values) => {
                    let mut differs = false;
                    for (place, value) in (4..).zip(values) {
                        differs |= at(place)? != ValueRef::from(value);
                    }
                    differs.then_some(What::Changed)
                }
                None => {
                    let is_retired = matches!(retired, ValueRef::Integer(_));
                    (!is_retired).then_some(What::TakenAway)
                }
            };
            self.rows.extend(what.map(|what| Differs {
                what,
                id: id.to_owned(),
                values: wanted.unwrap_or_default(),
            }));
        }
        Ok(count == STEP)
    }
}

/// What is to be done so that a [`Table`] has the [`Wanted`] rows, as a comparison found it.
pub struct Difference<'a> {
    table: &'a Table,
    table_was_empty: bool,
    rows: Vec<Differs<'a>>,
}

impl Difference<'_> {
    /// How many rows are to be written. With none there is nothing to [apply](Self::apply).
    ///
    /// That there are none proves nothing after a change of which [nobody knows](super::ChangeError::NotKnown), because a
    /// comparison can read what the next start does not find. Only a change that says that it is stored proves it.
    #[must_use]
    pub const fn rows(&self) -> usize {
        self.rows.len()
    }

    /// To how many of them this is to be done.
    #[must_use]
    pub fn count(&self, what: What) -> usize {
        self.rows.iter().filter(|row| row.what == what).count()
    }

    /// The first id of them, in the order of the ids.
    ///
    /// It can be that of a row that only the table has. Somebody who altered the file may have put any text there, so it is
    /// on one line and cut after 256 bytes.
    #[must_use]
    pub fn first(&self) -> Option<String> {
        let first = self.rows.iter().map(|row| &row.id).min()?;
        Some(bounded(&String::from_utf8_lossy(first)))
    }

    /// Whether the table had no row at all, also none that is [not to be changed here](Table::only). So whoever tells of
    /// the difference can tell a table that is filled for the first time from one that somebody has altered.
    #[must_use]
    pub const fn table_was_empty(&self) -> bool {
        self.table_was_empty
    }

    /// Writes the difference as a part of `change`. `revision` is the number of the site revision that the table follows
    /// now, which a row that is [retired](Gone::Retired) gets.
    ///
    /// The rows are written in the order of [`What`], and those of one kind in the order of their ids. So a unique index over
    /// another column refuses two rows that swap a value, three that pass it around, and one that takes the value of a row that
    /// is changed after it. In a table that [retires](Gone::Retired) it also refuses the value of a row that stays retired. The
    /// same comes again at every start. So this is not for a table with such an index, unless the caller rules these cases out.
    ///
    /// # Errors
    ///
    /// [`NotFollowed::CameBetween`], [`NotFollowed::NotRetired`] and [`NotFollowed::Store`]. Some of the rows can be written by
    /// then, so give the error back from the closure of the [change](Writer::change), which stores nothing then.
    pub fn apply(&self, change: &Transaction<'_>, revision: u64) -> Result<(), NotFollowed> {
        let table = self.table;
        let why = |error| table.shape.why(change, error);
        let number = i64::try_from(revision)
            .map_err(|error| why(rusqlite::Error::ToSqlConversionFailure(error.into())))?;
        let number = [Value::Integer(number)];
        let word = table.only.map(|(_, word)| ValueRef::from(word));
        for what in [
            What::TakenAway,
            What::Changed,
            What::BroughtBack,
            What::Added,
        ] {
            let mut rows = self.rows.iter().filter(|row| row.what == what).peekable();
            if rows.peek().is_none() {
                continue;
            }
            let mut statement = change.prepare(&table.write(what)).map_err(why)?;
            for row in rows {
                let is_retired = what == What::TakenAway && table.retired().is_some();
                let writes = if is_retired { &number } else { row.values };
                let id = ValueRef::Text(&row.id);
                let again = (what == What::Added).then_some(id);
                let values = writes.iter().map(ValueRef::from);
                let values = values.chain([id]).chain(word).chain(again);
                let touched = statement.execute(params_from_iter(values));
                let touched = touched.map_err(|error| {
                    // For any other statement it can be a wanted value that has the wrong type.
                    let is_of_type =
                        error.sqlite_extended_error_code() == Some(ffi::SQLITE_CONSTRAINT_DATATYPE);
                    match why(error) {
                        StoreError::Sqlite(_) if is_retired && is_of_type => {
                            NotFollowed::NotRetired {
                                table: table.shape.name,
                                id: bounded(&String::from_utf8_lossy(&row.id)),
                            }
                        }
                        error => error.into(),
                    }
                })?;
                if touched != 1 {
                    return Err(NotFollowed::CameBetween);
                }
            }
        }
        Ok(())
    }
}

/// What is wrong with a [`Table`] or with the rows that are [wanted](Wanted::of) of it: a defect of whoever gives them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Misuse {
    /// This name of the table or of a column has something else in it than lower-case letters, digits and `_`, or does not
    /// begin with a letter.
    NotPlain(&'static str),
    /// The table with this name is one of `kelva-base`, such as the journal, or of SQLite.
    OfTheStore(&'static str),
    /// The table with this name has no unique index over the id alone.
    NoIndexById(&'static str),
    /// No column of the table with this name is to be written.
    NoColumn(&'static str),
    /// This column is named for two things.
    ColumnTwice(&'static str),
    /// Two rows have this id.
    WantedTwice(String),
    /// The row with this id has more or fewer values than there are columns.
    WrongCount(String),
    /// The row with this id has a value that is not a number, for which the store would keep nothing.
    NotANumber(String),
}

impl fmt::Display for Misuse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPlain(name) => write!(f, "{name:?} is no name of a table or a column here"),
            Self::OfTheStore(table) => write!(f, "the table {table} belongs to the store itself"),
            Self::NoIndexById(table) => write!(f, "the table {table} has no unique index by id"),
            Self::NoColumn(table) => write!(f, "no column of the table {table} is to be written"),
            Self::ColumnTwice(column) => write!(f, "the column {column} is named twice"),
            Self::WantedTwice(id) => write!(f, "two rows have the id {}", bounded(id)),
            Self::WrongCount(id) => {
                let id = bounded(id);
                write!(f, "the row {id} has not one value for each column")
            }
            Self::NotANumber(id) => {
                let id = bounded(id);
                write!(f, "the row {id} has a value that is not a number")
            }
        }
    }
}

impl Error for Misuse {}

/// Why a table does not follow. Of what a row says, none of them has more in it than the id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotFollowed {
    /// A row that the change needs is another one than at the comparison: it is there by now, it is gone, it is retired, or
    /// it is [not to be changed here](Table::only) any more. Nothing of the change may be stored. Compare again.
    CameBetween,
    /// These wanted ids, in their order, have a row that is [not to be changed here](Table::only). Nothing takes such a row
    /// over, and nothing puts it right.
    Taken(Vec<String>),
    /// The table with this name has a row without a text as its id, or one with another id than the index has for it. So the file
    /// is damaged, or somebody has altered it.
    WrongId(&'static str),
    /// A row that is not wanted any more keeps a value of a type that its column does not take, and SQLite does not write to
    /// it. One flipped bit in the file is enough to make a text a blob. Nothing of the change may be stored, and the row stays
    /// as it is. This does not say whether the row could be put right if it were wanted.
    NotRetired {
        /// The name of the table.
        table: &'static str,
        /// The id of the row. It comes from the file, so it is on one line and cut after 256 bytes.
        id: String,
    },
    /// The store did not do it.
    Store(StoreError),
}

impl From<StoreError> for NotFollowed {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for NotFollowed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CameBetween => f.write_str("somebody else has changed a row meanwhile"),
            Self::Taken(ids) => {
                let (first, count) = (ids.first().map_or("", String::as_str), ids.len());
                let first = bounded(first);
                write!(f, "{count} ids belong to other rows, the first is {first}")
            }
            Self::WrongId(table) => write!(
                f,
                "a row of the table {table} has no text as its id, or another one than its index"
            ),
            Self::NotRetired { table, id } => write!(
                f,
                "a row of the table {table} has a value of the wrong type and cannot be retired: {id}"
            ),
            Self::Store(error) => error.fmt(f),
        }
    }
}

impl Error for NotFollowed {}
