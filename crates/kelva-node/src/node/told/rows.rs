//! The table of the troubles that are told and not over, and every statement on it.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::LazyLock;

use kelva_base::id::{DeviceId, EntityId, ID_LEN, NetworkId};
use kelva_base::journal::{NEXT_NUMBER, NotAppended};
use kelva_base::store::{ChangeError, Done, Prepared, ServiceWriter, Shape, Statement, StoreError};
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Row as Columns, Transaction};

use super::entries::cleaned;
use super::words::{DeviceTold, NetworkTold, State};

/// A row for each network and device that was told to be in trouble, with the state that was told and the number of the entry
/// that did so. One that was told to be well has none.
///
/// It is of the record kind queue: it says where the node is in what it has told. So it is changed in place, and it still
/// means something after a start. It is in a bundle and in no export of the site.
pub(in crate::node) const SHAPE: Shape = Shape {
    name: "node_told_health",
    table: "\
CREATE TABLE node_told_health (
    subject TEXT NOT NULL CHECK (octet_length(subject) <= 29),
    state TEXT NOT NULL CHECK (state IN (
        'degraded', 'down',
        'slow', 'back_unconfirmed', 'changed', 'moved', 'offline', 'no_route', 'replaced'
    )),
    entry INTEGER NOT NULL CHECK (entry > 0)
) STRICT",
    indexes: &[(
        "node_told_health_by_subject",
        "CREATE UNIQUE INDEX node_told_health_by_subject ON node_told_health (subject)",
    )],
};

/// The most bytes that the word of a state has.
const LONGEST_WORD: usize = "back_unconfirmed".len();

/// Each row, with its row id. Anybody may have written into the file, so a value that is longer than the node writes it is
/// not even read, and comes out as no bytes.
static ROWS: LazyLock<String> = LazyLock::new(|| {
    format!(
        "SELECT rowid,
            CASE WHEN octet_length(subject) > {ID_LEN} THEN x'' ELSE subject END,
            CASE WHEN octet_length(state) > {LONGEST_WORD} THEN x'' ELSE state END,
            entry
        FROM node_told_health"
    )
});

// The entry is appended right after each of these, and nobody else appends before the change is over. Each looks for its row in
// the table itself, as the reading does. With a damaged row the index can have another subject than the table, and then a
// change would not find the row that the reading shows.
static BEGINS: LazyLock<String> = LazyLock::new(|| {
    format!(
        "INSERT INTO node_told_health (subject, state, entry) SELECT :subject, :state, {NEXT_NUMBER}
        WHERE NOT EXISTS (SELECT 1 FROM node_told_health NOT INDEXED WHERE subject = :subject)"
    )
});
static CHANGES: LazyLock<String> = LazyLock::new(|| {
    format!(
        "UPDATE node_told_health NOT INDEXED SET state = :state, entry = {NEXT_NUMBER}
        WHERE subject = :subject AND state = :before AND entry = :entry"
    )
});
const ENDS: &str = "DELETE FROM node_told_health NOT INDEXED
    WHERE subject = :subject AND state = :before AND entry = :entry";

const TAKE_AWAY: &str = "DELETE FROM node_told_health WHERE rowid = :row";

/// What is in the row of a network or a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Row<S> {
    /// What was told last. It is never the best state.
    pub(super) state: S,
    /// The number of the entry that told it. It is only ever compared.
    pub(super) entry: i64,
}

/// Puts the state `after` into the row of `subject`, or takes that away when `after` is the best one. It changes nothing
/// when the row is not `before`, so nothing that is stored is stored a second time.
pub(super) fn puts<S: State>(subject: S::Of, before: Option<Row<S>>, after: S) -> Statement {
    let text = |text: &dyn fmt::Display| Value::Text(text.to_string());
    let mut values = vec![(":subject", text(&subject))];
    if let Some(Row { state, entry }) = before {
        values.push((":before", text(&state.word())));
        values.push((":entry", Value::Integer(entry)));
    }
    if after == S::BEST {
        return Statement::new(ENDS, values);
    }
    values.push((":state", text(&after.word())));
    Statement::new(if before.is_some() { &CHANGES } else { &BEGINS }, values)
}

/// Every row, at one moment.
#[derive(Debug, Default)]
pub(in crate::node) struct Rows {
    pub(super) networks: BTreeMap<NetworkId, Row<NetworkTold>>,
    pub(super) devices: BTreeMap<DeviceId, Row<DeviceTold>>,
    pub(super) unreadable: Vec<Unreadable>,
}

/// A row that says nothing: its subject is no id of a network or a device, or its state is no word for one in trouble.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unreadable {
    /// Its row id.
    pub(super) row: i64,
    /// What stands there, with a bound and nothing in it that cannot be seen.
    pub(super) subject: String,
    pub(super) state: String,
}

impl Unreadable {
    /// Whether one of `rows` is, or was meant to be, the row of `subject`.
    pub(super) fn is_any_of(rows: &[Self], subject: EntityId) -> bool {
        // Most often there is none, and this is asked for every network and device.
        !rows.is_empty() && {
            let subject = subject.to_string();
            rows.iter().any(|row| row.subject == subject)
        }
    }

    /// Takes it away, whatever it says. Nobody may have added a row since it was read, which could have the same row id.
    pub(super) fn goes(&self) -> Result<Prepared, StoreError> {
        let row = vec![(":row", Value::Integer(self.row))];
        Prepared::of(Some(Statement::new(TAKE_AWAY, row)), Vec::new())
    }
}

impl Rows {
    fn read(moment: &Transaction<'_>) -> Result<Self, StoreError> {
        let why = |error| SHAPE.why(moment, error);
        let mut rows = Self::default();
        let mut query = moment.prepare(&ROWS).map_err(why)?;
        let mut found = query.query([]).map_err(why)?;
        while let Some(row) = found.next().map_err(why)? {
            rows.take(row).map_err(why)?;
        }
        Ok(rows)
    }

    fn take(&mut self, row: &Columns<'_>) -> rusqlite::Result<()> {
        let (subject, state) = (text_in(row.get_ref(1)?), text_in(row.get_ref(2)?));
        let entry = row.get_ref(3)?.as_i64();
        if let (Ok(subject), Ok(state), Ok(entry)) = (&subject, &state, entry) {
            if let Some((network, state)) = of_one::<NetworkTold>(subject, state) {
                self.networks.insert(network, Row { state, entry });
                return Ok(());
            }
            if let Some((device, state)) = of_one::<DeviceTold>(subject, state) {
                self.devices.insert(device, Row { state, entry });
                return Ok(());
            }
        }
        self.unreadable.push(Unreadable {
            row: row.get(0)?,
            subject: cleaned(&subject.unwrap_or_else(|other| other)),
            state: cleaned(&state.unwrap_or_else(|other| other)),
        });
        Ok(())
    }
}

/// The text in a column. The error is what to say of anything else.
fn text_in(value: ValueRef<'_>) -> Result<String, String> {
    match value {
        ValueRef::Blob([]) => Err("(longer than any that the node writes)".to_owned()),
        // No statement finds it as a text, whatever its bytes are.
        ValueRef::Blob(bytes) => Err(String::from_utf8_lossy(bytes).into_owned()),
        // SQLite keeps any bytes as a text.
        ValueRef::Text(bytes) => match str::from_utf8(bytes) {
            Ok(text) => Ok(text.to_owned()),
            Err(_) => Err(String::from_utf8_lossy(bytes).into_owned()),
        },
        other => Err(format!("({})", other.data_type())),
    }
}

/// The network or device, and its trouble. `None` when one of the two texts is none of these.
fn of_one<S: State<Of: std::str::FromStr>>(subject: &str, state: &str) -> Option<(S::Of, S)> {
    let is_it = |it: &S| *it > S::BEST && it.word() == state;
    let state = S::ALL.iter().copied().find(is_it)?;
    Some((subject.parse().ok()?, state))
}

/// What the table and the journal are to whoever tells of the health: one prepared change after the other, and every row.
pub(in crate::node) trait Keeps {
    /// Stores all of `change` or nothing of it, as [`ServiceWriter::change`] does.
    fn change(&mut self, change: &Prepared) -> Result<Done, ChangeError<NotAppended>>;

    /// Every row as it is now.
    ///
    /// # Errors
    ///
    /// [`StoreError`], also when nobody can know whether the next start finds the same.
    fn rows(&mut self) -> Result<Rows, StoreError>;
}

/// One with the tables of [`SHAPE`], of the journal and of its others.
impl Keeps for ServiceWriter {
    fn change(&mut self, change: &Prepared) -> Result<Done, ChangeError<NotAppended>> {
        Self::change(self, change)
    }

    fn rows(&mut self) -> Result<Rows, StoreError> {
        let rows = self.read(Rows::read)?;
        // A connection still reads files that are no longer at their paths, and that nobody may ever open again.
        if !self.has_its_files() {
            return Err(StoreError::Gone);
        }
        Ok(rows)
    }
}
