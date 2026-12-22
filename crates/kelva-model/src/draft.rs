//! A draft: changes to the site configuration that somebody collects before they are published.
//!
//! Nothing that runs is touched by a draft. It has a title, an author and a list of [changes](DraftChange), each of
//! which is one row: what it was and what it is to be. What comes of the changes together is in the
//! plan.
//!
//! # A ledger record
//!
//! A draft has an id of its own, `dr_`, and it is never deleted. Its [state](State) goes one way: from open to
//! published or to discarded, and then nothing about it changes any more. The changes are rows of their own, by the
//! draft and a number that counts from 1. One that somebody takes back is marked, with who did it and when, and stays.
//!
//! The [journal](kelva_base::journal) has an entry when a draft is opened and when it is discarded, stored with it or
//! not at all. A draft that is [published] gets none here: the entry of the publication names it. The
//! changes have none either, because their own rows say who made them and when.
//!
//! # Every step in two parts
//!
//! The first part gives a [`Prepared`] step: [`open`], [`add`], [`take_back`] or [`discard`]. It checks everything that
//! can be checked without the lock of the node store, and works out what a row was, for which it may read a whole
//! section. The second is [`Prepared::store`], in a [change](kelva_base::store::Writer::change), and writes rows.
//!
//! # Two people at one draft
//!
//! Every step names the [revision](DraftRef) of the draft that its caller has seen, and raises it. When the draft has
//! another one by then, the step is refused with the present one. So nobody changes what they have not seen, and what
//! the first part has read is still so in the second.
//!
//! The same holds for a second try when [nobody knows](kelva_base::store::ChangeError::NotKnown) whether a step is
//! stored: it is refused when the first was. For the opening of a draft that is [`DraftRefused::IdTaken`].
//!
//! # What a change says that a row was
//!
//! Nobody has to say it, and nobody can: it is what the draft has made of the row so far, or else the row of the head
//! at that time. When the head has another one by the time of the plan, the plan says so.

mod refused;
mod table;

use std::collections::BTreeMap;
use std::time::SystemTime;

use kelva_base::id::DraftId;
use kelva_base::journal::{Act, Actor, ActorWords, Entry, Outcome, Stamp, Subject, append};
use rusqlite::Transaction;
use serde_json::{Value, json};

pub use self::refused::{Bound, DraftRefused, NotAChange};
pub use self::table::SHAPES;
use crate::canonical;
use crate::record::{RECORDS, Record, shown};
use crate::revision::{self, Digests};
use crate::rows::{Fields, RowId, Rows};
use crate::value::{LONGEST_TEXT, is_line};

/// The most changes in one call. As many, with [`LARGEST_CALL`] of rows, held the lock of the store for 4 ms in the median
/// and 22 ms at most when it was measured on a laptop, of the 50 that one change should take. Whoever brings a whole site
/// calls several times.
pub const MOST_IN_A_CALL: usize = 1_000;

/// The most bytes of rows in one call, before and after each change together: a kilobyte for each of the most changes,
/// where a point has about 300 bytes.
pub const LARGEST_CALL: usize = 1024 * 1024;

/// The most changes in one draft, those that were taken back too. The largest section that there can be has about
/// 28,000 points, and a draft may bring all of them with what they mean.
pub const MOST_IN_A_DRAFT: usize = 50_000;

/// The most bytes of rows in one draft, before and after each change together: twice what one section has at most. It
/// bounds the memory that a plan takes.
pub const LARGEST_DRAFT: usize = 2 * canonical::MAX_BYTES;

/// The most bytes in one row, as its canonical text. A point has about 300.
pub const LONGEST_ROW: usize = 64 * 1024;

/// The most bytes in a reason: a paragraph.
pub const LONGEST_REASON: usize = 1024;

/// The most changes that [`changes`] gives at a time: what one call can bring.
pub const LONGEST_PAGE: usize = 1_000;

/// A draft, and its revision that somebody has seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraftRef {
    /// Its id.
    pub id: DraftId,
    /// The number of its own that every step raises. The first one is 1. It is none of the site's revisions.
    pub revision: u64,
}

/// Who takes a step, and when.
#[derive(Clone, Debug)]
pub struct By {
    /// Who. Nobody checks here whether they may.
    pub actor: Actor,
    /// When.
    pub stamp: Stamp,
    /// The name of the API's operation when a call caused the step. It is in the entry of the journal, for a step that
    /// has one.
    pub operation: Option<&'static str>,
}

/// Where a change came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The workspace.
    Workspace,
    /// A command of the command line tool that changes one thing.
    CommandLine,
    /// A text that says what the site is to be.
    TextFile,
    /// An agent.
    Agent,
    /// The node itself, for what its own settings file says of the site.
    Node,
}

impl Source {
    /// Every source.
    pub const ALL: [Self; 5] = [
        Self::Workspace,
        Self::CommandLine,
        Self::TextFile,
        Self::Agent,
        Self::Node,
    ];

    /// Its one spelling in the store, the API and the exports.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::CommandLine => "command_line",
            Self::TextFile => "text_file",
            Self::Agent => "agent",
            Self::Node => "node",
        }
    }
}

/// What somebody wants a row to be.
#[derive(Clone, Copy, Debug)]
pub struct RowChange<'a> {
    /// The name of its record.
    pub record: &'a str,
    /// What it is found by: one line of at most [`LONGEST_TEXT`] bytes.
    pub key: &'a str,
    /// Every field that it is to have, and not only those that change. `None` takes the row away.
    pub after: Option<&'a Fields>,
    /// Why, in one line of at most [`LONGEST_REASON`] bytes.
    pub reason: Option<&'a str>,
}

/// A draft, without its changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// Its id and the revision that it has now.
    pub at: DraftRef,
    /// What it is about, in the author's words.
    pub title: String,
    /// Who opened it.
    pub author: ActorWords,
    /// When.
    pub opened_at: SystemTime,
    /// What became of it.
    pub state: State,
}

/// What became of a draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// It takes changes, and can be published or discarded.
    Open,
    /// It is the site revision with this number.
    Published(u64),
    /// Somebody has given it up. It stays readable.
    Discarded,
}

impl State {
    /// Its one spelling in the store, the API and the exports.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Published(_) => "published",
            Self::Discarded => "discarded",
        }
    }
}

/// One change of a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftChange {
    /// Its number in the draft, from 1 on.
    pub ordinal: u64,
    /// The row.
    pub row: RowId,
    /// Who made it.
    pub by: ActorWords,
    /// When.
    pub at: SystemTime,
    /// Where it came from.
    pub source: Source,
    /// Why, if somebody said so.
    pub reason: Option<String>,
    /// The row as it was. `None` when there was none.
    pub before: Option<Fields>,
    /// The row as it is to be. `None` when it is to go.
    pub after: Option<Fields>,
    /// Who took the change back and when. It counts for nothing then.
    pub taken_back: Option<(ActorWords, SystemTime)>,
}

/// A step that is ready to be stored.
#[derive(Clone)]
pub struct Prepared {
    id: DraftId,
    step: Step,
    who: String,
    at_utc_us: i64,
    entry: Option<Entry>,
}

/// What a step writes. All but the first are on the revision of the draft that they name.
#[derive(Clone)]
enum Step {
    Open { title: String },
    Add { on: u64, rows: Vec<NewRow> },
    TakeBack { on: u64, ordinal: i64 },
    Discard { on: u64 },
}

/// A row of the table of the changes that is not there yet.
#[derive(Clone)]
struct NewRow {
    ordinal: i64,
    record: &'static str,
    key: String,
    source: Source,
    reason: Option<String>,
    before: Option<String>,
    after: Option<String>,
}

/// Opens a draft with nothing in it. `id` was minted for it, and `title` is one line of at most [`LONGEST_TEXT`] bytes.
/// Whoever takes it from a person cleans it first, like any text from outside.
///
/// # Errors
///
/// [`DraftRefused::Title`].
pub fn open(id: DraftId, title: &str, by: &By) -> Result<Prepared, DraftRefused> {
    if !is_line(title, LONGEST_TEXT) {
        return Err(DraftRefused::Title);
    }
    let body = json!({ "title": title });
    let title = title.to_owned();
    Prepared::journaled(id, Step::Open { title }, by, "model.draft.opened", body)
}

/// Adds `changes` to a draft, all of them or none, in their order. One can be of a row that an earlier one has changed.
///
/// Only the form is checked here: the record and the fields are declared, and the row has a canonical text. What the
/// values are and where they lead is in the findings of the plan, so a draft can hold what is not right
/// yet.
///
/// # Errors
///
/// [`DraftRefused`], with the first change that cannot be drafted.
pub fn add(
    moment: &Transaction<'_>,
    draft: DraftRef,
    changes: &[RowChange<'_>],
    source: Source,
    by: &By,
) -> Result<Prepared, DraftRefused> {
    add_of(RECORDS, moment, draft, changes, source, by)
}

/// Like [`add`], for the rows of these records.
fn add_of(
    declared: &[Record],
    moment: &Transaction<'_>,
    draft: DraftRef,
    changes: &[RowChange<'_>],
    source: Source,
    by: &By,
) -> Result<Prepared, DraftRefused> {
    if changes.is_empty() {
        let (at, why) = (0, NotAChange::Nothing);
        return Err(DraftRefused::Change { at, why });
    }
    Bound::ChangesInACall.holds(changes.len())?;
    expect_open(moment, draft)?;
    let (count, bytes) = table::size(moment, draft.id)?;
    Bound::ChangesInADraft.holds(count + changes.len())?;

    let head = revision::head_record(moment)?;
    let mut head = Rows::of(moment, head.as_ref().map(|head| &head.digests));
    // What this call has made of a row so far.
    let mut made: BTreeMap<(&str, &str), Option<String>> = BTreeMap::new();
    let mut rows = Vec::with_capacity(changes.len());
    let mut added = 0;
    for (at, change) in changes.iter().enumerate() {
        let refused = |why| DraftRefused::Change { at, why };
        let record = declared.iter().find(|record| record.name == change.record);
        let record =
            record.ok_or_else(|| refused(NotAChange::NoSuchRecord(shown(change.record))))?;
        let after = change.checked(record).map_err(refused)?;
        let row = (record.name, change.key);
        let before = if let Some(before) = made.get(&row) {
            before.clone()
        } else if let Some(before) = table::latest(moment, draft.id, row)? {
            before
        } else {
            let fields = head.row(record, change.key)?;
            fields.map(canonical::write_row).transpose()?
        };
        if before == after {
            return Err(refused(NotAChange::Nothing));
        }
        added += table::length(&before) + table::length(&after);
        Bound::BytesInACall.holds(added)?;
        made.insert(row, after.clone());
        rows.push(NewRow {
            // No draft has more than fit.
            ordinal: (count + at + 1) as i64,
            record: record.name,
            key: change.key.to_owned(),
            source,
            reason: change.reason.map(str::to_owned),
            before,
            after,
        });
    }
    Bound::BytesInADraft.holds(bytes + added)?;
    let on = draft.revision;
    Prepared::of(draft.id, Step::Add { on, rows }, by, None)
}

/// Takes back the change with this number. The draft is then as if it had never been made.
///
/// # Errors
///
/// [`DraftRefused::NoSuchChange`], also when it was taken back before, and [`DraftRefused::LaterChange`] when a later
/// change of the same row still counts: that one has the whole row, with everything that this one has done to it. The
/// later one is taken back first.
pub fn take_back(
    moment: &Transaction<'_>,
    draft: DraftRef,
    ordinal: u64,
    by: &By,
) -> Result<Prepared, DraftRefused> {
    expect_open(moment, draft)?;
    let change = i64::try_from(ordinal).ok();
    let last = change.map(|change| table::last_of_its_row(moment, draft.id, change));
    match (change, last.transpose()?.flatten()) {
        (Some(ordinal), Some(last)) if ordinal == last => {
            let on = draft.revision;
            Prepared::of(draft.id, Step::TakeBack { on, ordinal }, by, None)
        }
        (Some(_), Some(last)) => Err(DraftRefused::LaterChange {
            change: ordinal,
            later: last.unsigned_abs(),
        }),
        _ => Err(DraftRefused::NoSuchChange(ordinal)),
    }
}

/// Gives a draft up. It takes no change any more, and everything in it stays readable.
///
/// # Errors
///
/// [`DraftRefused::Entry`], when the journal cannot take the entry.
pub fn discard(draft: DraftRef, by: &By) -> Result<Prepared, DraftRefused> {
    let on = draft.revision;
    let body = json!({ "revision": on });
    Prepared::journaled(
        draft.id,
        Step::Discard { on },
        by,
        "model.draft.discarded",
        body,
    )
}

impl RowChange<'_> {
    /// The canonical text of the row that is to be there, when a draft can hold this change.
    fn checked(&self, record: &Record) -> Result<Option<String>, NotAChange> {
        if !is_line(self.key, LONGEST_TEXT) {
            return Err(NotAChange::Key);
        }
        let mut reason = self.reason.iter();
        if !reason.all(|reason| is_line(reason, LONGEST_REASON)) {
            return Err(NotAChange::Reason);
        }
        let Some(after) = self.after else {
            return Ok(None);
        };
        for field in after.keys() {
            record.configured(field).map_err(NotAChange::Field)?;
        }
        let after = canonical::write_row(after).map_err(NotAChange::Form)?;
        if after.len() > LONGEST_ROW {
            return Err(NotAChange::TooLong);
        }
        Ok(Some(after))
    }
}

impl Prepared {
    fn of(id: DraftId, step: Step, by: &By, entry: Option<Entry>) -> Result<Self, DraftRefused> {
        Ok(Self {
            id,
            step,
            who: table::json(&by.actor.words())?,
            at_utc_us: by.stamp.at_utc_us(),
            entry,
        })
    }

    fn journaled(
        id: DraftId,
        step: Step,
        by: &By,
        kind: &'static str,
        body: Value,
    ) -> Result<Self, DraftRefused> {
        let entry = Entry::of(Act {
            stamp: by.stamp.clone(),
            kind,
            source: None,
            operation: by.operation,
            actor: by.actor.clone(),
            subject: Subject::of(id),
            others: Vec::new(),
            outcome: Some(Outcome::Applied),
            body,
        })?;
        Self::of(id, step, by, Some(entry))
    }

    /// Stores the step inside `change`, with its entry in the journal if it has one, and gives the draft as it is then.
    /// That counts once the change is [stored](kelva_base::store::Writer::change).
    ///
    /// The writer of the change has the tables of [`SHAPES`] and the two of the [journal](kelva_base::journal).
    ///
    /// # Errors
    ///
    /// [`DraftRefused`], when the draft is not open or has another revision than the step is on, or when the store
    /// or the journal does not take it. The change is to be given up then.
    pub fn store(&self, change: &Transaction<'_>) -> Result<DraftRef, DraftRefused> {
        let Self { id, who, .. } = self;
        let draft = match &self.step {
            Step::Open { title } => {
                if table::find(change, *id)?.is_some() {
                    return Err(DraftRefused::IdTaken(*id));
                }
                table::open(change, *id, title, who, self.at_utc_us)?;
                DraftRef {
                    id: *id,
                    revision: 1,
                }
            }
            Step::Add { on, rows } => {
                let raised = raise(change, *id, *on, State::Open)?;
                table::add(change, *id, rows, who, self.at_utc_us)?;
                raised
            }
            Step::TakeBack { on, ordinal } => {
                let raised = raise(change, *id, *on, State::Open)?;
                table::take_back(change, *id, *ordinal, who, self.at_utc_us)?;
                raised
            }
            Step::Discard { on } => raise(change, *id, *on, State::Discarded)?,
        };
        if let Some(entry) = &self.entry {
            append(change, entry)?;
        }
        Ok(draft)
    }
}

/// Says of `draft` that it is the revision with these digests, inside the change that has just
/// [published](crate::revision::publish) it. Nothing else makes a draft a published one.
///
/// It writes no entry into the journal, because the one of the publication names the draft.
///
/// # Errors
///
/// [`DraftRefused`], also when somebody has changed the draft since the sections of the revision were made. The change
/// is to be given up then, and the revision with it.
pub fn published(
    change: &Transaction<'_>,
    draft: DraftRef,
    revision: &Digests,
) -> Result<(), DraftRefused> {
    let state = State::Published(revision.revision());
    raise(change, draft.id, draft.revision, state).map(drop)
}

/// The next revision of an open draft, which has `state` from then on. This is the one place where a draft changes.
fn raise(
    change: &Transaction<'_>,
    id: DraftId,
    revision: u64,
    state: State,
) -> Result<DraftRef, DraftRefused> {
    expect_open(change, DraftRef { id, revision })?;
    table::raise(change, id, state)?;
    let revision = revision + 1;
    Ok(DraftRef { id, revision })
}

/// The draft, when it is open and has exactly this revision.
fn expect_open(moment: &Transaction<'_>, draft: DraftRef) -> Result<Draft, DraftRefused> {
    let found = read_open(moment, draft.id)?;
    if found.at != draft {
        return Err(DraftRefused::Moved {
            given: draft.revision,
            present: found.at.revision,
        });
    }
    Ok(found)
}

/// The draft, when it is open.
fn read_open(moment: &Transaction<'_>, id: DraftId) -> Result<Draft, DraftRefused> {
    let found = read(moment, id)?;
    match found.state {
        State::Open => Ok(found),
        state => Err(DraftRefused::NotOpen(state)),
    }
}

/// The draft with this id, whatever became of it.
///
/// # Errors
///
/// [`DraftRefused::NoSuchDraft`], and [`DraftRefused::Store`] also when the row is none that the node writes.
pub fn read(moment: &Transaction<'_>, id: DraftId) -> Result<Draft, DraftRefused> {
    table::find(moment, id)?.ok_or(DraftRefused::NoSuchDraft(id))
}

/// The changes of the draft with this id after the one with the number `after`, in their order, also those that were
/// taken back. `after` is 0 for the first ones, and then the last number that came, until nothing comes.
///
/// At most [`LONGEST_PAGE`] come at a time, and fewer when their rows have [`LARGEST_CALL`] bytes before that.
///
/// # Errors
///
/// Those of [`read`](fn@read), and [`DraftRefused::Rows`].
pub fn changes(
    moment: &Transaction<'_>,
    id: DraftId,
    after: u64,
) -> Result<Vec<DraftChange>, DraftRefused> {
    read(moment, id)?;
    table::changes(moment, id, i64::try_from(after).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests;
