//! The journal entries of a draft: that of its publication, with what holds the draft against it, and what that of its
//! opening says of who opened it and why.

use std::fmt;

use kelva_base::digest::Digest;
use kelva_base::id::DraftId;
use kelva_base::journal::{
    self, Act, Actor, Body, Entry, LONGEST_BODY, NoEntry, NodeService, Outcome, Stamp, StoredEntry,
    Subject,
};
use kelva_base::store::StoreError;
use rusqlite::{OptionalExtension, Transaction};
use serde_json::{Map, Value};

use super::{Draft, DraftRefused, State, digest, read, table};
use crate::journal::{DraftOpened, RevisionPublished};
use crate::plan::ToPublish;
use crate::revision::{ChangedBy, Digests};

/// Where the entry has the number of the site revision.
const SITE_REVISION: &str = "site_revision";

/// Where it has the digest of the site revision, and that of the node file.
const DIGEST: &str = "digest";
const NODE_FILE: &str = "node_file";

/// Where the entry of an opening says which site revisions the draft reverses.
const REVERSES: &str = "reverses";

/// Who publishes, in the words of the entry. Only the [publisher](crate::publish) makes one, from
/// [`PublishedBy`](crate::publish::PublishedBy).
pub(crate) struct Publishing {
    pub(crate) actor: Actor,
    /// The digest of the node file, exactly when the actor is that.
    pub(crate) node_file: Option<Digest>,
}

/// The one entry of a publication. It says which site revision the draft became, which revision of the draft that was,
/// the digests of both, how many rows of each class it changed, which subsystems have said that they can take it, and
/// which node file has made it. `prepared` is `None` when nothing of the node ran that could be asked.
///
/// # Errors
///
/// [`DraftRefused::Entry`].
pub(crate) fn publication(
    what: &ToPublish,
    revision: &Digests,
    prepared: Option<&[&'static str]>,
    (by, operation, stamp): (&Publishing, Option<&'static str>, Stamp),
) -> Result<Entry, DraftRefused> {
    let classes = what.classes();
    let classes = classes.iter().map(|(class, count)| (class.code(), count));
    let body = RevisionPublished {
        changes: what.changes.to_string(),
        classes: classes.collect(),
        digest: revision.digest().to_string(),
        draft_revision: what.draft.revision,
        node_file: by.node_file.map(|digest| digest.to_string()),
        prepared,
        site_revision: revision.revision(),
    };
    let entry = Entry::of(Act {
        stamp,
        source: None,
        operation,
        actor: by.actor.clone(),
        subject: Subject::of(what.draft.id),
        others: Vec::new(),
        outcome: Some(Outcome::Applied),
        body,
    });
    Ok(entry?)
}

/// What of the entry the draft is held against.
fn names(
    draft_revision: u64,
    site_revision: u64,
    changes: impl fmt::Display,
) -> Map<String, Value> {
    [
        ("draft_revision", draft_revision.into()),
        (SITE_REVISION, site_revision.into()),
        ("changes", changes.to_string().into()),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into_iter()
    .collect()
}

/// A draft that is not as the entry of its publication says: somebody has altered it, or the disk has. What was published
/// is in the site revision, and not in the changes that this draft has now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAsPublished {
    /// The draft.
    pub draft: DraftId,
    /// The number of the site revision that was made of it: the one that the entry names, and without an entry that can be
    /// read the one that the draft says. `None` when neither says one.
    pub site_revision: Option<u64>,
    /// What does not match.
    pub why: NoMatch,
}

/// What of a draft is not as it was published.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoMatch {
    /// The draft says that it is published, and the journal has no entry of that.
    NoEntry,
    /// The entry names other changes, another revision of the draft or another site revision.
    Changes,
    /// The journal has the entry, and the draft is not a published one any more.
    State,
}

impl fmt::Display for NotAsPublished {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the draft {} is not as it was published: ", self.draft)?;
        f.write_str(match self.why {
            NoMatch::NoEntry => "the node journal has no entry of that",
            NoMatch::Changes => "it is not the one that the node journal names",
            NoMatch::State => "the node journal says that it was published, and the draft does not",
        })?;
        match self.site_revision {
            Some(revision) => {
                write!(f, ". What was published is in the site revision {revision}")
            }
            None => Ok(()),
        }
    }
}

/// The body of the entry of the publication of this draft: `None` when there is no entry, and an empty one when there is
/// one that no node writes.
fn published_as(
    moment: &Transaction<'_>,
    draft: DraftId,
) -> Result<Option<Map<String, Value>>, DraftRefused> {
    let sql = "\
SELECT CASE WHEN octet_length(body) <= ?3 THEN body END FROM base_journal
WHERE subject = ?1 AND kind = ?2 ORDER BY sequence DESC LIMIT 1";
    let kind = RevisionPublished::KIND.name();
    let which = (draft.to_string(), kind, LONGEST_BODY as i64);
    let body = moment.query_row(sql, which, |row| Ok(row.get::<_, String>(0).ok()));
    let body = body
        .optional()
        .map_err(|error| journal::SHAPE.why(moment, error))?;
    let body = body.map(|body| body.and_then(|body| serde_json::from_str(&body).ok()));
    Ok(body.map(Option::unwrap_or_default))
}

/// Refuses a draft that was published before, whatever it says of itself. No draft becomes two revisions, also when
/// somebody has set it back to an open one in the file.
///
/// # Errors
///
/// [`DraftRefused::WasPublished`].
pub(crate) fn expect_never_published(
    moment: &Transaction<'_>,
    draft: DraftId,
) -> Result<(), DraftRefused> {
    let Some(entry) = published_as(moment, draft)? else {
        return Ok(());
    };
    Err(DraftRefused::WasPublished(NotAsPublished {
        draft,
        site_revision: site_revision(&entry),
        why: NoMatch::State,
    }))
}

fn site_revision(entry: &Map<String, Value>) -> Option<u64> {
    entry.get(SITE_REVISION)?.as_u64()
}

/// Whose the site revision with these digests is, as the entry of its publication says.
///
/// The way there is the draft that became the revision. It has to be published as this one, with exactly one such entry,
/// and that has to name this number and this digest. Whatever else is wrong with the draft does not matter, because the
/// entry says it. Somebody can have altered the store so that an entry of another draft names this revision too. That
/// one is not looked for: it would take a walk through the whole journal.
///
/// # Errors
///
/// [`StoreError`]. Whatever somebody has altered is [`ChangedBy::NobodyCanSay`].
pub(crate) fn published_by(
    moment: &Transaction<'_>,
    revision: &Digests,
) -> Result<ChangedBy, StoreError> {
    let Some(id) = table::of_site_revision(moment, revision.revision())? else {
        return Ok(ChangedBy::NobodyCanSay);
    };
    match read(moment, id) {
        Ok(draft) if draft.state == State::Published(revision.revision()) => {}
        Err(DraftRefused::Store(error)) => return Err(error),
        _ => return Ok(ChangedBy::NobodyCanSay),
    }
    let entry = only_entry(moment, id, RevisionPublished::KIND.name())?;
    Ok(entry.map_or(ChangedBy::NobodyCanSay, |entry| {
        says(entry.actor.words().service(), &entry.body, revision)
    }))
}

/// The one entry of `kind` about this draft. `None` when there is none, when there are more, and when nobody can read it.
fn only_entry(
    moment: &Transaction<'_>,
    draft: DraftId,
    kind: &str,
) -> Result<Option<StoredEntry>, StoreError> {
    let why = |error| journal::SHAPE.why(moment, error);
    let sql = "SELECT sequence FROM base_journal WHERE subject = ?1 AND kind = ?2 LIMIT 2";
    let mut query = moment.prepare(sql).map_err(why)?;
    let entries = query.query_map((draft.to_string(), kind), |row| row.get(0));
    let entries: Result<Vec<i64>, _> = entries.map_err(why)?.collect();
    let entries = entries.map_err(why)?;
    let [Ok(sequence)] = entries.into_iter().map(u64::try_from).collect::<Vec<_>>()[..] else {
        return Ok(None);
    };
    match journal::entry_of_kind(moment, kind, sequence) {
        Ok(entry) => Ok(Some(entry)),
        Err(NoEntry::Store(error)) => Err(error),
        Err(_) => Ok(None),
    }
}

/// Why the node file may not publish a draft: it publishes only one that it has opened itself and that takes no revision back.
///
/// This says who has opened the draft, and not who has made each change in it: as long as it is open, somebody else can add
/// one. So whoever publishes as the node file also holds the draft and the rows of the plan against what they have filled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotOfTheFile {
    /// Somebody else has opened it.
    OpenedByAnother,
    /// It was opened to take published revisions back.
    IsARollback,
    /// The entry of its opening is missing or altered, is there twice, or is of somebody else than the draft says.
    NobodyCanSay,
}

/// Refuses a draft that the node file has not opened, and one that is a rollback.
///
/// The draft itself says who has opened it. Whether it was opened as a rollback only the journal says: the mark of
/// [who fills it](super::filling) goes when it is whole.
///
/// # Errors
///
/// [`DraftRefused::NotOfTheFile`]. [`DraftRefused::NoSuchDraft`] and [`DraftRefused::Altered`] as for [`read`], so also when
/// nobody can read who has opened it.
pub(crate) fn expect_of_the_file(
    moment: &Transaction<'_>,
    draft: DraftId,
) -> Result<(), DraftRefused> {
    const FILE: Option<NodeService> = Some(NodeService::NodeFile);
    let refused = |why| Err(DraftRefused::NotOfTheFile(why));
    if read(moment, draft)?.author.service() != FILE {
        return refused(NotOfTheFile::OpenedByAnother);
    }
    let entry = only_entry(moment, draft, DraftOpened::KIND.name())?;
    let entry = entry.filter(|entry| entry.actor.words().service() == FILE);
    let body = entry.and_then(|entry| serde_json::from_str::<Map<_, Value>>(&entry.body).ok());
    match body.map(|body| body.contains_key(REVERSES)) {
        Some(false) => Ok(()),
        Some(true) => refused(NotOfTheFile::IsARollback),
        None => refused(NotOfTheFile::NobodyCanSay),
    }
}

/// Whose this revision is by the body of an entry that this part of the node has made, or somebody else for `None`.
pub(super) fn says(service: Option<NodeService>, body: &str, revision: &Digests) -> ChangedBy {
    let body: Map<String, Value> = serde_json::from_str(body).unwrap_or_default();
    let is_it = site_revision(&body) == Some(revision.revision())
        && body.get(DIGEST).and_then(Value::as_str) == Some(&revision.digest().to_string());
    let is_the_file = service == Some(NodeService::NodeFile);
    match body.get(NODE_FILE) {
        None if is_it && !is_the_file => ChangedBy::SomebodyElse,
        Some(Value::String(file)) if is_it && is_the_file => file
            .parse()
            .map_or(ChangedBy::NobodyCanSay, ChangedBy::NodeFile),
        _ => ChangedBy::NobodyCanSay,
    }
}

/// Holds a draft against the entry of its publication, and names it when they differ. `None` when they do not, and for a
/// draft that was never published, of which no entry says what it has to be.
///
/// That is a change that is altered, gone, added or in another place, another number of the draft or of the site revision,
/// and also a draft that somebody has set back to an open or a discarded one. Whether somebody has altered the entry as
/// well, the [check of the journal](kelva_base::journal::check_chain) finds.
///
/// # Errors
///
/// [`DraftRefused`], when the store cannot be read.
pub fn altered_since(
    moment: &Transaction<'_>,
    draft: &Draft,
) -> Result<Option<NotAsPublished>, DraftRefused> {
    let entry = published_as(moment, draft.at.id)?;
    let (says, why) = match (draft.state, &entry) {
        (State::Published(revision), None) => (Some(revision), NoMatch::NoEntry),
        (State::Published(revision), Some(entry)) => {
            let changes = match digest(moment, draft.at.id) {
                Ok(changes) => Some(changes),
                Err(DraftRefused::Altered(_)) => None,
                Err(refused) => return Err(refused),
            };
            let is_the_same = changes.is_some_and(|changes| {
                // The publication has raised its revision by one.
                let names = names(draft.at.revision.saturating_sub(1), revision, changes);
                names
                    .iter()
                    .all(|(name, value)| entry.get(name) == Some(value))
            });
            if is_the_same {
                return Ok(None);
            }
            (Some(revision), NoMatch::Changes)
        }
        (_, Some(_)) => (None, NoMatch::State),
        (_, None) => return Ok(None),
    };
    Ok(Some(NotAsPublished {
        draft: draft.at.id,
        site_revision: entry.as_ref().and_then(site_revision).or(says),
        why,
    }))
}
