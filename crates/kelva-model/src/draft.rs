//! A draft: changes to the site configuration that somebody collects before they are published.
//!
//! Nothing that runs is touched by a draft. It has a title, an author and a list of [changes](DraftChange), each of
//! which is one row: what it was and what it is to be. What comes of the changes together is in the
//! [plan](crate::plan).
//!
//! # A ledger record
//!
//! A draft has an id of its own, `dr_`, and it is never deleted. Its [state](State) goes one way: from open to
//! published or to discarded, and then nothing about it changes any more. The changes are rows of their own, by the
//! draft and a number that counts from 1. One that somebody takes back is marked, with who did it and when, and stays.
//!
//! The [journal](kelva_base::journal) has an entry when a draft is opened and when it is discarded, stored with it or
//! not at all. That of a [rollback](crate::rollback) names the site revisions which the draft reverses. A draft that is
//! published gets no entry here: the one of the
//! [publication](crate::publish) names it, and [a read](changes) holds the changes against that one. The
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
//! The site moves on as well while somebody edits a draft. A change has the whole row, so one that is made from a row
//! that somebody else has published anew since would undo that in silence. So [`add`] also takes the number of the site
//! revision that its caller has read, and refuses the change when the row is another one in the head, or is in only one
//! of the two. When the draft has changed the row before, its own revision says what the caller has seen.
//!
//! Each change keeps that number, and one of a row that the draft has changed before keeps that of the first, whatever
//! its caller says. So the plan goes on saying that somebody else has published the row since, until the change is taken
//! back and made again.
//!
//! # What takes more than one call
//!
//! Whatever brings more than [one call](MOST_IN_A_CALL) takes fills a draft that is [opened for that](filling), and nobody
//! else changes it until it is whole. Everybody can discard it.
//!
//! The node file opens drafts too, and nobody goes on with one that a start before has left. So a start
//! [discards them all](discard_all_of) before it opens its own.
//!
//! # When nobody knows whether a step is stored
//!
//! After a [`NotKnown`](kelva_base::store::ChangeError::NotKnown) the same step can be tried again. It is refused when
//! the first try was stored, and nothing is there twice. To find out which it was:
//!
//! - The opening: [`DraftRefused::IdTaken`] says that it was stored, because the id was minted for this one draft.
//! - Every other step: [`DraftRefused::Moved`] or [`DraftRefused::NotOpen`] say only that the draft has moved, and that
//!   can be somebody else's step. [Read](changes) what came after the last change that the caller knows, and compare who
//!   made it and when, to the microsecond. For a change that was taken back that is in its mark, and for a draft that was
//!   discarded [in the draft](Draft::discarded).
//!
//! # What a change says that a row was
//!
//! Nobody has to say it, and nobody can: it is what the draft has made of the row so far, or else the row of the head
//! at that time, which is what the caller has seen. When the head has another one by the time of the plan, the plan
//! says so.

mod digest;
mod entry;
pub mod filling;
mod refused;
mod table;

use std::collections::BTreeMap;
use std::fmt;
use std::time::SystemTime;

use kelva_base::digest::Digest;
use kelva_base::id::DraftId;
use kelva_base::journal::{
    Act, Actor, ActorWords, Body, Entry, NodeService, Outcome, Stamp, Subject, append,
};
use kelva_base::redacted::Personal;
use rusqlite::Transaction;

pub(crate) use self::digest::digest;
pub use self::entry::{NoMatch, NotAsPublished, NotOfTheFile, altered_since};
pub(crate) use self::entry::{
    Publishing, expect_never_published, expect_of_the_file, publication, published_by,
};
use self::filling::Filling;
pub use self::refused::{Bound, DraftRefused, NotAChange};
pub use self::table::SHAPES;
pub(crate) use self::table::{count, numbers_and_rows, other_open, texts};
use crate::canonical::{self, Reason};
use crate::journal::{DraftDiscarded, DraftOpened, Reverses};
use crate::record::{RECORDS, Record, shown};
use crate::revision::{self, Digests};
use crate::rows::{Fields, RowId, Rows};
use crate::value::{LONGEST_TEXT, is_line};

/// The most changes in one call. Whoever brings a whole site calls several times.
pub const MOST_IN_A_CALL: usize = 1_000;

/// The most bytes in one call: the keys, the reasons, and the rows before and after each change. That is some 800 new
/// points.
///
/// This and [`MOST_IN_A_CALL`] bound how long a call holds the lock of the node store, which is to be at most 50 ms. The
/// measurement among the tests, `lock_time_of_a_call`, makes 50 calls of each of five shapes. On a laptop the slowest
/// shape was that of a thousand small rows, in a draft that grew to 50,000 changes: 8.5 ms in the median when the drive
/// wrote its cache out. The slowest single call took 26 ms, and 42 ms in a run beside other builds. That an edge
/// processor takes five times as long is an assumption, and nothing was measured on one. With it the median is 43 ms, and
/// a single call can pass the 50.
pub const LARGEST_CALL: usize = 256 * 1024;

/// The most changes in one draft, those that were taken back too. The largest section that there can be has about
/// 28,000 points, and a draft may bring all of them with what they mean.
pub const MOST_IN_A_DRAFT: usize = 60_000;

/// The most bytes in one draft, counted as in one call and with the changes that were taken back: twice what one section
/// has at most. What the rows take in memory has [a limit of its own](crate::load::HEAVIEST_LOAD).
pub const LARGEST_DRAFT: usize = 2 * canonical::MAX_BYTES;

/// The most bytes in one row, as its canonical text. A point has about 300.
pub const LONGEST_ROW: usize = 64 * 1024;

/// How deep lists and objects may stand in each other in one row, which is the first of them. The parts of an address
/// are in the second.
pub const DEEPEST_ROW: usize = 8;

/// The most bytes in a reason: a paragraph.
pub const LONGEST_REASON: usize = 1024;

/// The most changes that [`changes`] gives at a time: what one call can bring.
pub const LONGEST_PAGE: usize = 1_000;

/// The most open drafts that [`discard_all_of`] discards. The node file is the one part of the node that opens drafts as
/// itself. Every start discards them all before it opens the next, and a start opens one, so there is one at most. More than
/// this are there only when somebody has written them into the file.
pub const MOST_OPEN_OF_A_SERVICE: usize = 100;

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
#[derive(Clone, Copy)]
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

/// A draft, without its changes. Its debug form does not show the title.
#[derive(Clone, PartialEq, Eq)]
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
    /// What fills it, for as long as it is not whole. It is never there on a published draft, and it stays on one that was
    /// discarded before it was whole.
    pub filling: Option<Filling>,
    /// Who discarded it and when, as its entry in the journal says. It is there exactly when the state is
    /// [`Discarded`](State::Discarded). Of a published one the site revision says who and when.
    pub discarded: Option<(ActorWords, SystemTime)>,
}

/// Without the title, because this goes into the log.
impl fmt::Debug for Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Draft")
            .field("at", &self.at)
            .field("author", &self.author)
            .field("opened_at", &self.opened_at)
            .field("state", &self.state)
            .field("filling", &self.filling)
            .field("discarded", &self.discarded)
            .finish_non_exhaustive()
    }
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

/// One change of a draft. Its debug form shows neither the reason nor the rows.
#[derive(Clone, PartialEq, Eq)]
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
    /// The site revision that the row was read in before this draft changed it: the same for every change of the row
    /// from the first one that counts. `None` when there was no revision.
    pub read_in: Option<u64>,
    /// The row as it was. `None` when there was none.
    pub before: Option<Fields>,
    /// The row as it is to be. `None` when it is to go.
    pub after: Option<Fields>,
    /// Who took the change back and when. It counts for nothing then.
    pub taken_back: Option<(ActorWords, SystemTime)>,
}

/// Without the reason and the rows, because this goes into the log.
impl fmt::Debug for DraftChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DraftChange")
            .field("ordinal", &self.ordinal)
            .field("row", &self.row)
            .field("by", &self.by)
            .field("at", &self.at)
            .field("source", &self.source)
            .field("read_in", &self.read_in)
            .field("taken_back", &self.taken_back)
            .finish_non_exhaustive()
    }
}

/// A step that is ready to be stored.
#[derive(Clone)]
pub struct Prepared {
    id: DraftId,
    step: Step,
    who: Personal<String>,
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
    read_in: Option<u64>,
    before: Option<String>,
    after: Option<String>,
}

/// What a draft has made of a row so far.
#[derive(Clone)]
struct Made {
    row: Option<String>,
    /// The site revision that the row was read in before all that.
    read_in: Option<u64>,
}

/// Opens a draft with nothing in it. `id` was minted for it, and `title` is one line of at most [`LONGEST_TEXT`] bytes.
/// Whoever takes it from a person cleans it first, like any text from outside.
///
/// # Errors
///
/// [`DraftRefused::Title`].
pub fn open(id: DraftId, title: &str, by: &By) -> Result<Prepared, DraftRefused> {
    open_for(id, title, None, by)
}

/// Like [`open`]. The entry in the journal says which site revisions the draft `reverses`, if it does.
fn open_for(
    id: DraftId,
    title: &str,
    reverses: Option<Reverses>,
    by: &By,
) -> Result<Prepared, DraftRefused> {
    if !is_line(title, LONGEST_TEXT) {
        return Err(DraftRefused::Title);
    }
    let body = DraftOpened { reverses, title };
    let title = title.to_owned();
    Prepared::journaled(id, Step::Open { title }, by, body)
}

/// Adds `changes` to a draft, all of them or none, in their order. One can be of a row that an earlier one has changed.
///
/// `read_in` is the number of the site revision that the caller has read the rows in, and `None` when there was none. A
/// change of a row that is another one in the head is refused, whoever has published that, unless the draft has changed
/// the row before. What else has changed since does not matter.
///
/// Only the form is checked here: the record and the fields are declared, and the row has a canonical text. What the
/// values are and where they lead is in the findings of the [plan](crate::plan), so a draft can hold what is not right
/// yet.
///
/// # Errors
///
/// [`DraftRefused`], with the first change that cannot be drafted: [`NotAChange::RowMoved`] for one of a row that is
/// another one by now. [`DraftRefused::Revision`] also when there is no revision with the number `read_in`.
/// [`DraftRefused::BeingFilled`] until the draft is whole, whatever revision of it the caller has seen.
pub fn add(
    moment: &Transaction<'_>,
    draft: DraftRef,
    read_in: Option<u64>,
    changes: &[RowChange<'_>],
    source: Source,
    by: &By,
) -> Result<Prepared, DraftRefused> {
    add_of(RECORDS, moment, draft, read_in, changes, source, by)
}

/// Like [`add`], for the rows of these records.
pub(crate) fn add_of(
    declared: &[Record],
    moment: &Transaction<'_>,
    draft: DraftRef,
    read_in: Option<u64>,
    changes: &[RowChange<'_>],
    source: Source,
    by: &By,
) -> Result<Prepared, DraftRefused> {
    expect_not_being_filled(moment, draft.id)?;
    let rows = new_rows(declared, moment, draft, read_in, changes, source)?;
    let on = draft.revision;
    Ok(Prepared::of(draft.id, Step::Add { on, rows }, by, None))
}

/// The rows that these changes are in the draft, whoever may add them.
fn new_rows(
    declared: &[Record],
    moment: &Transaction<'_>,
    draft: DraftRef,
    read_in: Option<u64>,
    changes: &[RowChange<'_>],
    source: Source,
) -> Result<Vec<NewRow>, DraftRefused> {
    if changes.is_empty() {
        let (at, why) = (0, NotAChange::Nothing);
        return Err(DraftRefused::Change { at, why });
    }
    Bound::ChangesInACall.holds(changes.len())?;
    expect_open(moment, draft)?;
    let (count, bytes) = table::size(moment, draft.id)?;
    Bound::ChangesInADraft.holds(count + changes.len())?;

    let head = revision::head_record(moment)?.map(|head| head.digests);
    let seen = read_in.map(|number| revision::read_record(moment, number));
    let seen = seen.transpose()?.map(|seen| seen.digests);
    let mut present = Rows::of(moment, head.as_ref());
    let mut seen = Rows::of(moment, seen.as_ref());
    // Of each row, by the draft and then by this call as well.
    let wanted = changes.iter().map(|change| (change.record, change.key));
    let mut made = table::made(moment, draft.id, wanted, |made| made)?;
    let mut rows = Vec::with_capacity(changes.len());
    let mut added = 0;
    for (at, change) in changes.iter().enumerate() {
        let refused = |why| DraftRefused::Change { at, why };
        let record = declared.iter().find(|record| record.name == change.record);
        let record =
            record.ok_or_else(|| refused(NotAChange::NoSuchRecord(shown(change.record))))?;
        let after = change.checked(record).map_err(refused)?;
        let row = (record.name, change.key);
        let last = if let Some(last) = made.remove(&row) {
            last
        } else {
            let may_differ = !seen.has_the_same(&present, record.section);
            let fields = present.row(record, change.key)?;
            if may_differ && seen.row(record, change.key)? != fields {
                let head = head.as_ref().map_or(0, Digests::revision);
                let (record, key) = (record.name.to_owned(), change.key.to_owned());
                let row = RowId { record, key };
                return Err(refused(NotAChange::RowMoved { row, head }));
            }
            // It comes from such a text.
            let depth = canonical::DEPTH_OF_A_ROW;
            let text = fields.map(|it| canonical::write_row(it, canonical::MAX_BYTES, depth));
            let text = text.transpose();
            let text = text.map_err(|form| refused(NotAChange::Form(form)))?;
            Made { row: text, read_in }
        };
        let (before, read_in) = (last.row, last.read_in);
        if before == after {
            return Err(refused(NotAChange::Nothing));
        }
        let texts = [change.reason, before.as_deref(), after.as_deref()];
        added += change.key.len() + texts.map(table::length).iter().sum::<usize>();
        Bound::BytesInACall.holds(added)?;
        let now = Made {
            row: after.clone(),
            read_in,
        };
        made.insert(row, now);
        rows.push(NewRow {
            // No draft has more than fit.
            ordinal: (count + at + 1) as i64,
            record: record.name,
            key: change.key.to_owned(),
            source,
            reason: change.reason.map(str::to_owned),
            read_in,
            before,
            after,
        });
    }
    Bound::BytesInADraft.holds(bytes + added)?;
    Ok(rows)
}

/// Takes back the change with this number. The draft is then as if it had never been made.
///
/// # Errors
///
/// [`DraftRefused::NoSuchChange`], also when it was taken back before, and [`DraftRefused::LaterChange`] when a later
/// change of the same row still counts: that one has the whole row, with everything that this one has done to it. The
/// later one is taken back first. [`DraftRefused::BeingFilled`] as for [`add`].
pub fn take_back(
    moment: &Transaction<'_>,
    draft: DraftRef,
    ordinal: u64,
    by: &By,
) -> Result<Prepared, DraftRefused> {
    expect_not_being_filled(moment, draft.id)?;
    expect_open(moment, draft)?;
    // Or a change could be taken back in a draft of which another one is gone.
    table::size(moment, draft.id)?;
    let change = i64::try_from(ordinal).ok();
    let last = change.map(|change| table::last_of_its_row(moment, draft.id, change));
    match (change, last.transpose()?.flatten()) {
        (Some(change), Some(last)) if ordinal == last => {
            let (on, ordinal) = (draft.revision, change);
            Ok(Prepared::of(
                draft.id,
                Step::TakeBack { on, ordinal },
                by,
                None,
            ))
        }
        (Some(_), Some(later)) => Err(DraftRefused::LaterChange {
            change: ordinal,
            later,
        }),
        _ => Err(DraftRefused::NoSuchChange(ordinal)),
    }
}

/// Gives a draft up. It takes no change any more, and everything in it stays readable. The draft itself then says who did
/// it and when, like the entry in the journal.
///
/// # Errors
///
/// [`DraftRefused::Entry`], when the journal cannot take the entry.
pub fn discard(draft: DraftRef, by: &By) -> Result<Prepared, DraftRefused> {
    let on = draft.revision;
    let body = DraftDiscarded { revision: on };
    Prepared::journaled(draft.id, Step::Discard { on }, by, body)
}

/// What became of the open drafts of a part of the node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[must_use = "whoever asked says that drafts are altered"]
pub struct AllDiscarded {
    /// How many were discarded. The journal has an entry for each.
    pub discarded: usize,
    /// How many stay as they are, because they are [altered](DraftRefused::Altered) or their id leads to no draft or to
    /// another one. Nobody can change or publish one of them.
    pub altered: usize,
}

/// Discards every open draft that this part of the node has opened, whole or still being [filled](filling), inside
/// `change`. That counts once the change is [stored](kelva_base::store::Writer::change), for all of them or for none.
///
/// [Its author](ActorWords::service) says whose a draft is, whatever id the part had then: it has another one when damage
/// took the first. A draft of anybody else stays as it is, also of somebody of the same name and whatever its title or its
/// mark says, and so does one of which nobody can read who opened it.
///
/// # Errors
///
/// Those of [`Prepared::store`], and [`DraftRefused::TooMuch`] when there are more than [`MOST_OPEN_OF_A_SERVICE`]. The
/// change is to be given up then. A draft that is altered is no error, because it would be one for ever, and nothing of it
/// is written.
pub fn discard_all_of(
    change: &Transaction<'_>,
    author: NodeService,
    by: &By,
) -> Result<AllDiscarded, DraftRefused> {
    let found = table::open_of(change, author, MOST_OPEN_OF_A_SERVICE)?;
    Bound::OpenOfAService.holds(found.len())?;
    let mut all = AllDiscarded::default();
    for id in found {
        // This looks at the whole row before anything of it is written. A refusal after that is of the store itself.
        match id.map(|id| read(change, id)).transpose() {
            Ok(Some(draft)) => {
                discard(draft.at, by)?.store(change)?;
                all.discarded += 1;
            }
            Ok(None) | Err(DraftRefused::Altered(_)) => all.altered += 1,
            Err(refused) => return Err(refused),
        }
    }
    Ok(all)
}

/// How many of the changes with these bytes each call brings, one call after the other. One that is too large for any
/// call has one of its own, which is refused then.
pub(crate) fn in_calls(bytes: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut calls = Vec::new();
    let mut room = 0;
    for bytes in bytes {
        match calls.last_mut() {
            Some(count) if *count < MOST_IN_A_CALL && bytes <= room => {
                *count += 1;
                room -= bytes;
            }
            _ => {
                calls.push(1);
                room = LARGEST_CALL.saturating_sub(bytes);
            }
        }
    }
    calls
}

impl<'a> RowChange<'a> {
    /// That this row is to be so, or to go for `None`.
    pub(crate) const fn to(row: &'a RowId, after: Option<&'a Fields>) -> Self {
        Self {
            record: row.record.as_str(),
            key: row.key.as_str(),
            after,
            reason: None,
        }
    }
}

impl RowChange<'_> {
    /// The canonical text of the row that is to be there, when a draft can hold this change.
    pub(crate) fn checked(&self, record: &Record) -> Result<Option<String>, NotAChange> {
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
        match canonical::write_row(after, LONGEST_ROW, DEEPEST_ROW) {
            Ok(after) => Ok(Some(after)),
            Err(refused) if refused.reason == Reason::TooLong => Err(NotAChange::TooLong),
            Err(refused) if refused.reason == Reason::TooDeep => Err(NotAChange::TooDeep),
            Err(refused) => Err(NotAChange::Form(refused)),
        }
    }
}

impl Prepared {
    fn of(id: DraftId, step: Step, by: &By, entry: Option<Entry>) -> Self {
        Self {
            id,
            step,
            who: by.actor.to_stored(),
            at_utc_us: by.stamp.at_utc_us(),
            entry,
        }
    }

    fn journaled(id: DraftId, step: Step, by: &By, body: impl Body) -> Result<Self, DraftRefused> {
        let entry = Entry::of(Act {
            stamp: by.stamp.clone(),
            source: None,
            operation: by.operation,
            actor: by.actor.clone(),
            subject: Subject::of(id),
            others: Vec::new(),
            outcome: Some(Outcome::Applied),
            body,
        })?;
        Ok(Self::of(id, step, by, Some(entry)))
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
                let raised = raise(change, *id, *on, State::Open, None)?;
                table::add(change, *id, rows, who, self.at_utc_us)?;
                raised
            }
            Step::TakeBack { on, ordinal } => {
                let raised = raise(change, *id, *on, State::Open, None)?;
                table::take_back(change, *id, *ordinal, who, self.at_utc_us)?;
                raised
            }
            Step::Discard { on } => {
                let by = Some((who, self.at_utc_us));
                raise(change, *id, *on, State::Discarded, by)?
            }
        };
        if let Some(entry) = &self.entry {
            append(change, entry)?;
        }
        Ok(draft)
    }
}

/// Says of `draft` that it is the revision with these digests. Nothing else makes a draft a published one.
///
/// It belongs in the change in which the [publisher](crate::publish) makes the revision from this draft, and nowhere
/// else. It sees only that the revision is the head, and not what that was made from: called on
/// its own, it would take a head that somebody has published for something else.
///
/// It writes no entry into the journal, because the one of the publication names the draft.
///
/// # Errors
///
/// [`DraftRefused`], also when somebody has changed the draft since the sections of the revision were made.
/// [`DraftRefused::NotTheHead`] when the revision is not the head, and [`DraftRefused::IsAnotherDraft`] when another draft
/// is this revision already. The change is to be given up then, and the revision with it.
pub(crate) fn published(
    change: &Transaction<'_>,
    draft: DraftRef,
    revision: &Digests,
) -> Result<(), DraftRefused> {
    let head = revision::head_record(change)?;
    if head.is_none_or(|head| head.digests != *revision) {
        return Err(DraftRefused::NotTheHead(revision.revision()));
    }
    if table::is_another_draft(change, draft.id, revision.revision())? {
        return Err(DraftRefused::IsAnotherDraft(revision.revision()));
    }
    let state = State::Published(revision.revision());
    raise(change, draft.id, draft.revision, state, None).map(drop)
}

/// The next revision of an open draft, which has `state` from then on. This is the one place where a draft changes.
/// `discarded` is who gave it up, as a stored actor, and when.
fn raise(
    change: &Transaction<'_>,
    id: DraftId,
    revision: u64,
    state: State,
    discarded: Option<(&Personal<String>, i64)>,
) -> Result<DraftRef, DraftRefused> {
    expect_open(change, DraftRef { id, revision })?;
    table::raise(change, id, state, discarded)?;
    let revision = revision + 1;
    Ok(DraftRef { id, revision })
}

/// The draft, when it is open and has exactly this revision.
pub(crate) fn expect_open(
    moment: &Transaction<'_>,
    draft: DraftRef,
) -> Result<Draft, DraftRefused> {
    let found = read_open(moment, draft.id)?;
    if found.at != draft {
        return Err(DraftRefused::Moved {
            given: draft.revision,
            present: found.at.revision,
        });
    }
    Ok(found)
}

/// Refuses an open draft that is not whole yet: only the one who fills it adds to it.
fn expect_not_being_filled(moment: &Transaction<'_>, id: DraftId) -> Result<(), DraftRefused> {
    match read_open(moment, id)?.filling {
        Some(filling) => Err(DraftRefused::BeingFilled(filling)),
        None => Ok(()),
    }
}

/// The draft, when it is open.
pub(crate) fn read_open(moment: &Transaction<'_>, id: DraftId) -> Result<Draft, DraftRefused> {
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
/// [`DraftRefused::NoSuchDraft`], and [`DraftRefused::Altered`] when the row is none that the node writes.
pub fn read(moment: &Transaction<'_>, id: DraftId) -> Result<Draft, DraftRefused> {
    table::find(moment, id)?.ok_or(DraftRefused::NoSuchDraft(id))
}

/// The digest of the canonical text of a row. `None` is for one that is not there.
pub(crate) type RowDigest = Option<Digest>;

/// Of each row, by the name of its record and its key.
pub(crate) type RowDigests<'a> = BTreeMap<(&'a str, &'a str), RowDigest>;

pub(crate) fn digest_of_row(text: Option<&str>) -> RowDigest {
    text.map(|text| Digest::of(text.as_bytes()))
}

/// What the site revision with this number has made of each of these rows, for those of which a change of its draft counts.
/// Never more than one of them is in memory.
///
/// `None` when nobody can say so without the sections: the draft is gone or its index has lost it, its row leads to a draft
/// that is not this site revision, or it is not as it was [published](altered_since).
pub(crate) fn made_in<'a>(
    moment: &Transaction<'_>,
    site_revision: u64,
    rows: impl Iterator<Item = (&'a str, &'a str)>,
) -> Result<Option<RowDigests<'a>>, DraftRefused> {
    let Some(id) = table::of_site_revision(moment, site_revision)? else {
        return Ok(None);
    };
    let made = read(moment, id).and_then(|draft| {
        let is_it = draft.state == State::Published(site_revision);
        if !is_it || altered_since(moment, &draft)?.is_some() {
            return Ok(None);
        }
        table::made(moment, id, rows, |made| digest_of_row(made.row.as_deref())).map(Some)
    });
    match made {
        Err(DraftRefused::Altered(_) | DraftRefused::NoSuchDraft(_)) => Ok(None),
        made => made,
    }
}

/// Some of the changes of a draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// The changes, in their order.
    pub changes: Vec<DraftChange>,
    /// That these are not what was published: the draft is altered since. Whoever shows the changes shows this with
    /// them. It is `None` for a draft that was never published, because nobody can tell there.
    pub altered: Option<NotAsPublished>,
}

/// The changes of the draft with this id after the one with the number `after`, in their order, also those that were
/// taken back. `after` is 0 for the first ones, and then the last number that came, until nothing comes.
///
/// At most [`LONGEST_PAGE`] come at a time, and fewer when they have [`LARGEST_CALL`] bytes before that. Of a published
/// draft all changes are held against the journal each time, also those that are not in the page.
///
/// # Errors
///
/// Those of [`read`](fn@read). A page that would leave out a change, or have one that the node cannot have written, is an
/// error. A draft that was published gives an empty page then, with what says that it is [altered](Page::altered).
pub fn changes(moment: &Transaction<'_>, id: DraftId, after: u64) -> Result<Page, DraftRefused> {
    changes_of(RECORDS, moment, id, after)
}

/// Like [`changes`], for the rows of these records.
fn changes_of(
    declared: &[Record],
    moment: &Transaction<'_>,
    id: DraftId,
    after: u64,
) -> Result<Page, DraftRefused> {
    let altered = altered_since(moment, &read(moment, id)?)?;
    let after = i64::try_from(after).unwrap_or(i64::MAX);
    let changes = match table::changes(declared, moment, id, after) {
        // They cannot be shown, and that they are not what was published can be said.
        Err(DraftRefused::Altered(_)) if altered.is_some() => Vec::new(),
        changes => changes?,
    };
    Ok(Page { changes, altered })
}

#[cfg(test)]
pub(crate) mod tests;
