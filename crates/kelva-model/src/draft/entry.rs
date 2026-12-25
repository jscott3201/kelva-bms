//! The journal entry of the publication of a draft, and what holds the draft against it.

use std::fmt;

use kelva_base::digest::Digest;
use kelva_base::id::DraftId;
use kelva_base::journal::{self, Act, Actor, Body, Entry, LONGEST_BODY, Outcome, Stamp, Subject};
use rusqlite::{OptionalExtension, Transaction};
use serde_json::{Map, Value};

use super::{Draft, DraftRefused, State, digest};
use crate::journal::RevisionPublished;
use crate::plan::ToPublish;
use crate::revision::Digests;

/// Where the entry has the number of the site revision.
const SITE_REVISION: &str = "site_revision";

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
