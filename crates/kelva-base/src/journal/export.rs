//! A range of the journal as text, from which somebody outside of the node can work out every hash again.
//!
//! No operation of the API and no command calls this yet.

use std::error::Error;
use std::fmt;
use std::io::{self, Write};
use std::time::SystemTime;

use rusqlite::{OptionalExtension, Statement, Transaction, named_params};
use serde::ser::{Serialize, SerializeMap, Serializer};

use super::bytes::Value;
use super::check::{Broken, COLUMNS, Damage, Entries, Stored, is_of_a_page, why};
use super::entry::Subject;
use super::stamp::micros;
use crate::id::EntityId;
use crate::store::{Reader, Ready, StoreError};

/// Which entries an [`export`] takes: those for which everything holds that is given here. The default takes all.
///
/// By [`entity`](Self::entity) and by the numbers the entries are found in an index. By anything else the export walks
/// through every entry of the numbers, or of the entity when there is one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// No entry before the one with this number.
    pub first: Option<u64>,
    /// No entry after the one with this number.
    pub last: Option<u64>,
    /// Who acted: a person, an agent, an application or a node service. It is not the person for whom an agent did.
    pub principal: Option<EntityId>,
    /// What the entry is about, or named beside that. The whole id is compared. So what is about a
    /// [part](Subject::part) of a thing, such as one episode of a fault case, is not found by the thing.
    pub entity: Option<Subject>,
    /// The name of the API's operation, such as `points.command`.
    pub operation: Option<String>,
    /// What happened at this time or later, by the time of day that the node had. A clock can be set, so the entries
    /// of a time are not always one range of numbers.
    pub from: Option<SystemTime>,
    /// What happened before this time.
    pub until: Option<SystemTime>,
}

/// How an export writes the entries. Both are UTF-8.
///
/// Each entry has its columns under their names in the table and in their order there, then `side_subjects`, the ids
/// that it named beside its subject with the kind of each, and then its `hash`. So what the hash covers stands before
/// it, in the order in which it is covered: `docs/design/data-and-service-patterns.md`, "What the hash covers", says
/// how the bytes are made of it. For that every value goes out as it is stored:
///
/// - A hash is 64 lower-case hexadecimal digits.
/// - A number is a whole number of 64 bits, and yes and no are 1 and 0. Read them as such: a reader that keeps every
///   number as a floating-point one, as JavaScript does, loses the last digits of `boot_ns` once a machine has run for
///   104 days, and a spreadsheet keeps 15 digits. `source_utc_us` is what a device or a sender says, and can be any
///   number of 64 bits.
/// - The body is JSON, and goes out as a text with the stored letters. As an object it could be written in more than
///   one way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// JSON lines: one object for each entry, and a line feed after it. What is missing is `null`. The side subjects
    /// are a list of objects with a `subject` and a `subject_kind`.
    JsonLines,
    /// CSV as in RFC 4180: a row with the names, one row for each entry, and a carriage return and a line feed after
    /// each. What is missing is an empty cell, and no stored text is empty. The side subjects are one cell with the
    /// list that the JSON lines have.
    ///
    /// **A text that begins with `=`, `+`, `-`, `@`, a tab, a line break or an apostrophe has one more apostrophe
    /// before it**, since a spreadsheet would take most of these for a formula and run it. Take one apostrophe off
    /// every cell that begins with one, and each has its stored text again. A number has none, also a negative one.
    ///
    /// **Open it with a comma as the separator, and with no other.** A spreadsheet that splits at semicolons, as many do
    /// by the language of the machine, makes two cells of `Ann;=1+1`, and runs the second one.
    Csv,
}

/// The conditions beside the numbers and the entity.
const REST: &str = "\
(:principal IS NULL OR actor = :principal) AND (:operation IS NULL OR operation = :operation) \
AND (:from IS NULL OR at_utc_us >= :from) AND (:until IS NULL OR at_utc_us < :until)";

/// The entry `:first` alone. SQLite looks at no row after it, which can be on a damaged page. It names the entity
/// because every value that is given needs a place.
pub(super) const ITS_OWN_ROW: &str = "base_journal WHERE sequence = :first AND :entity IS :entity";

/// Asks for the lowest number from `:first` to `:last` among those of `found_in`, if [`REST`] holds for it.
pub(super) fn question(found_in: &str) -> String {
    format!(
        "SELECT sequence FROM {found_in} AND sequence BETWEEN :first AND :last AND {REST} \
         ORDER BY sequence LIMIT 1"
    )
}

impl Filter {
    /// Each asks for the lowest number from `:first` to `:last` that this takes, among those that one index finds.
    pub(super) fn questions(&self) -> Vec<String> {
        let found_in: &[&str] = match self.entity {
            // It names the entity too, because every value that is given needs a place.
            None => &["base_journal WHERE :entity IS NULL"],
            Some(_) => &[
                "base_journal WHERE subject = :entity",
                "base_journal_subject AS other JOIN base_journal USING (sequence) WHERE other.subject = :entity",
            ],
        };
        found_in.iter().map(|it| question(it)).collect()
    }

    /// Whether nothing is asked for but the numbers, so that none between the first and the last is left out.
    fn is_only_by_number(&self) -> bool {
        let only_by_number = Self {
            first: self.first,
            last: self.last,
            ..Self::default()
        };
        *self == only_by_number
    }

    /// Whether this takes `entry`, which has the number `sequence`. It is asked of the entry itself, because the number
    /// can come from an index that is wrong, or from a row that is out of its place and says the number of another one.
    /// `its_own` is the question of [`ITS_OWN_ROW`].
    fn takes(
        &self,
        view: &Transaction<'_>,
        its_own: &mut Ready<Statement<'_>>,
        sequence: i64,
        entry: &Stored<'_>,
    ) -> rusqlite::Result<bool> {
        if self.is_only_by_number() {
            return Ok(true);
        }
        let its_own = its_own.within(view);
        Ok(self.is_about(entry) && self.ask(its_own, sequence, sequence)?.is_some())
    }

    /// Whether `entry` names the entity.
    fn is_about(&self, entry: &Stored<'_>) -> bool {
        let Some(entity) = &self.entity else {
            return true;
        };
        let [.., subject, _, _, _, _] = &entry.columns;
        let mut others = entry.others.iter();
        *subject == entity.id().into() || others.any(|other| other.id() == entity.id())
    }

    /// The answer of SQLite to a [`question`].
    fn ask(
        &self,
        question: &mut Statement<'_>,
        first: i64,
        last: i64,
    ) -> rusqlite::Result<Option<i64>> {
        let values = named_params! {
            ":first": first,
            ":last": last,
            ":principal": self.principal.map(|id| id.to_string()),
            ":entity": self.entity.as_ref().map(Subject::id),
            ":operation": self.operation,
            ":from": self.from.map(micros),
            ":until": self.until.map(micros),
        };
        question.query_row(values, |row| row.get(0)).optional()
    }

    /// The answer to one of the [`questions`](Self::questions).
    fn next(
        &self,
        reader: &Reader,
        question: &mut Ready<Statement<'_>>,
        first: i64,
        last: i64,
    ) -> Result<Option<i64>, NotExported> {
        let answer = reader.read(|view| match self.ask(question.within(view), first, last) {
            // The number is that of the row to which the index leads. One from before would be found again and again.
            Ok(Some(number)) if !(first..=last).contains(&number) => Err(NotExported::Index),
            Ok(found) => Ok(Some(found)),
            Err(error) if is_of_a_page(&error) => Ok(None),
            Err(error) => Err(why(view, error).into()),
        })?;
        answer.map_or_else(|| self.next_one_by_one(reader, first, last), Ok)
    }

    /// The same without a question, which ends at a damaged page before it has an answer. The page can be behind `last`,
    /// or one of an index. So each entry is read by its number, up to the first that is damaged. A good one that this
    /// takes should have been the answer, and is not passed over.
    fn next_one_by_one(
        &self,
        reader: &Reader,
        first: i64,
        last: i64,
    ) -> Result<Option<i64>, NotExported> {
        let mut entries = reader.prepare(Entries::of, why)?;
        let mut its_own = reader.prepare(|it| it.prepare(&question(ITS_OWN_ROW)), why)?;
        for sequence in first.max(1)..=last {
            let takes = |view: &Transaction<'_>, entry: &Stored<'_>| {
                let is_taken = self.takes(view, &mut its_own, sequence, entry);
                is_taken.map_err(|error| why(view, error))
            };
            if read(reader, &mut entries, sequence, takes)?? {
                return Err(NotExported::Index);
            }
        }
        match self.entity {
            // The index has a damaged page, so nobody knows whether it had every entry before.
            Some(_) => Err(NotExported::Index),
            None => Ok(None),
        }
    }
}

/// Writes the entries that `filter` takes to `to`, in the order of their numbers, and gives how many there were. The
/// last one is at most the entry that is the newest when this begins.
///
/// `reader` is as for [`check_chain`](super::check_chain). One entry at a time is in memory, and while `to` takes it no
/// transaction goes on. So `to` may be slow, such as somebody who loads the file over a network. It gets the whole line of
/// an entry at once, and is flushed at the end.
///
/// Each entry can be checked by itself, because it has the hash of the entry before it. No entry goes out that cannot be
/// read, whose hash is wrong, or that `filter` does not take: the export ends there.
///
/// # What it leaves out
///
/// When `filter` has only numbers, or nothing, no number is passed over from the first (1 or more) to the last. The
/// export [ends](NotExported::Damaged) at one that has no entry, also when it is the last. When the last is above the
/// newest entry it ends at the newest, and does not say whether others were cut off behind that.
///
/// By anything else the numbers have gaps, and the export does not say whether an entry that it left out was removed, or
/// altered so that the filter did not find it, unless it comes upon one while it looks for a damaged page. A
/// [check](super::check_chain) of the whole chain says so.
///
/// Two things can be such that only SQLite's own `PRAGMA integrity_check` finds them. An entry that is not in the index
/// by which those of an [entity](Filter::entity) are found is left out. And when a row is out of its place in the table,
/// an export by anything but numbers can leave out entries, also before one that it names as damaged. When it is at the
/// end of the table, every export can end before the newest entry without an error.
///
/// # Errors
///
/// [`NotExported`]. What was written before it stands, and after an error of `to` a part of an entry can be the last
/// that it has.
pub fn export(
    reader: &Reader,
    filter: &Filter,
    format: Format,
    to: &mut impl Write,
) -> Result<u64, NotExported> {
    let newest: Option<i64> = reader.read(|view| {
        let newest = "SELECT max(sequence) FROM base_journal";
        match view.query_row(newest, [], |row| row.get(0)) {
            // The export goes on until it is there, and names it.
            Err(error) if is_of_a_page(&error) => Ok(Some(i64::MAX)),
            newest => newest.map_err(|error| why(view, error)),
        }
    })?;
    // No entry has a higher number than the store can hold.
    let stored = |number| i64::try_from(number).unwrap_or(i64::MAX);
    // A row that somebody has written below 1 is not passed over.
    let first = filter.first.map_or(i64::MIN, stored);
    let last = newest.map_or(i64::MIN, |newest| {
        filter.last.map_or(newest, |last| newest.min(stored(last)))
    });
    let mut entries = reader.prepare(Entries::of, why)?;
    let mut its_own = reader.prepare(|it| it.prepare(&question(ITS_OWN_ROW)), why)?;
    // The next number of each. Only the one whose number was taken is asked again, so none walks a way twice.
    let mut numbers = Vec::new();
    for question in filter.questions() {
        let mut question = reader.prepare(|it| it.prepare(&question), why)?;
        let next = filter.next(reader, &mut question, first, last)?;
        numbers.push((question, next));
    }

    let mut line = Vec::new();
    format.begin(&mut line);
    to.write_all(&line)?;
    let mut written = 0;
    // The number that is to come when none is left out. It is read whether it was found or not, and is missing then.
    let mut due = filter.is_only_by_number().then_some(first.max(1));
    loop {
        due = due.filter(|due| *due <= last);
        let found = numbers.iter().filter_map(|(_, next)| *next);
        let Some(sequence) = found.chain(due).min() else {
            break;
        };
        line.clear();
        let write = |view: &Transaction<'_>, entry: &Stored<'_>| -> Result<(), NotExported> {
            let is_taken = filter.takes(view, &mut its_own, sequence, entry);
            if !is_taken.map_err(|error| why(view, error))? {
                return Err(NotExported::Index);
            }
            Ok(format.write(entry, &mut line)?)
        };
        read(reader, &mut entries, sequence, write)??;
        to.write_all(&line)?;
        written += 1;
        let Some(from) = sequence.checked_add(1) else {
            break;
        };
        due = due.map(|_| from);
        for (question, next) in &mut numbers {
            if *next == Some(sequence) {
                *next = filter.next(reader, question, from, last)?;
            }
        }
    }
    to.flush()?;
    Ok(written)
}

/// Gives `take` the entry `sequence`, in a view that has ended when this returns.
fn read<T>(
    reader: &Reader,
    entries: &mut Ready<Entries<'_>>,
    sequence: i64,
    take: impl FnOnce(&Transaction<'_>, &Stored<'_>) -> T,
) -> Result<T, NotExported> {
    reader.read(|view| {
        let entries = entries.within(view);
        let read = entries.read(sequence, |entry| take(view, entry));
        let read = read.and_then(|read| read.ok_or(Damage::Missing.into()));
        read.map_err(|error| match error.at(view, sequence) {
            Ok(broken) => NotExported::Damaged(broken),
            Err(error) => NotExported::Store(error),
        })
    })
}

impl Format {
    /// What stands before the first entry.
    fn begin(self, line: &mut Vec<u8>) {
        if self == Self::Csv {
            for (name, _) in COLUMNS {
                line.extend_from_slice(name.as_bytes());
                line.push(b',');
            }
            line.extend_from_slice(b"side_subjects,hash\r\n");
        }
    }

    fn write(self, entry: &Stored<'_>, line: &mut Vec<u8>) -> io::Result<()> {
        match self {
            Self::JsonLines => {
                serde_json::to_writer(&mut *line, entry)?;
                line.push(b'\n');
            }
            Self::Csv => {
                for value in &entry.columns {
                    match value {
                        Value::Missing => (),
                        Value::Integer(number) => write!(line, "{number}")?,
                        Value::Text(text) => push_text(line, text),
                        Value::Blob(digest) => push_text(line, &hex(digest)),
                    }
                    line.push(b',');
                }
                push_text(line, &serde_json::to_string(&Beside(&entry.others))?);
                line.push(b',');
                push_text(line, &entry.hash.to_string());
                line.extend_from_slice(b"\r\n");
            }
        }
        Ok(())
    }
}

/// Writes one cell with `text`. The rule for the apostrophe is that of [`Format::Csv`].
fn push_text(line: &mut Vec<u8>, text: &str) {
    let is_marked = text.starts_with(['=', '+', '-', '@', '\t', '\r', '\n', '\'']);
    let mark = if is_marked { "'" } else { "" };
    let cell = if text.contains([',', '"', '\r', '\n']) {
        format!("\"{mark}{}\"", text.replace('"', "\"\""))
    } else {
        format!("{mark}{text}")
    };
    line.extend_from_slice(cell.as_bytes());
}

/// The digits of a stored digest, whatever its length is.
fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Serialize for Stored<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut fields = serializer.serialize_map(None)?;
        for ((name, _), value) in COLUMNS.iter().zip(&self.columns) {
            fields.serialize_entry(name, value)?;
        }
        fields.serialize_entry("side_subjects", &Beside(&self.others))?;
        fields.serialize_entry("hash", &self.hash.to_string())?;
        fields.end()
    }
}

impl Serialize for Value<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Missing => serializer.serialize_none(),
            Self::Integer(number) => serializer.serialize_i64(*number),
            Self::Text(text) => serializer.serialize_str(text),
            Self::Blob(digest) => serializer.serialize_str(&hex(digest)),
        }
    }
}

/// The side rows of an entry, in their order.
struct Beside<'a>(&'a [Subject]);

impl Serialize for Beside<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(Other))
    }
}

struct Other<'a>(&'a Subject);

impl Serialize for Other<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map([("subject", self.0.id()), ("subject_kind", self.0.kind())])
    }
}

/// Why an export ended before its last entry.
#[derive(Debug)]
pub enum NotExported {
    /// The store did not let it go on.
    Store(StoreError),
    /// An entry is damaged. Every entry before it that was asked for is written, unless an index or the table is out of
    /// order as [`export`] says, and none after it. Whoever wants those asks for them from the number after it on. When
    /// the newest entry is on a damaged page and the export was to begin after it, the number is the one that was asked
    /// for.
    Damaged(Broken),
    /// An index of the journal does not fit its table, or a row of the table is out of its place. The search led to an
    /// entry that was not asked for, or came upon a damaged page of an index. No entry is known to be damaged, and an
    /// export by numbers alone needs no index. SQLite's own `PRAGMA integrity_check` says what it is.
    Index,
    /// Whoever gets the export takes no more, such as a full disk or a connection that is gone.
    Writer(io::Error),
}

impl From<StoreError> for NotExported {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<io::Error> for NotExported {
    fn from(error: io::Error) -> Self {
        Self::Writer(error)
    }
}

impl fmt::Display for NotExported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::Damaged(broken) => write!(f, "the export ended early: {broken}"),
            Self::Index => f.write_str(
                "the export ended early: an index of the node journal does not fit its table, or a row of the table \
                 is out of its place. SQLite's `PRAGMA integrity_check` says which",
            ),
            Self::Writer(error) => write!(f, "the export cannot be written: {error}"),
        }
    }
}

impl Error for NotExported {}
