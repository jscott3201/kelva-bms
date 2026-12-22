//! The journal entry of the publication of a draft, and what holds the draft against it.

use std::fmt;

use kelva_base::id::DraftId;
use kelva_base::journal::{self, Act, Actor, Entry, LONGEST_BODY, Outcome, Stamp, Subject};
use rusqlite::{OptionalExtension, Transaction};
use serde_json::{Map, Value, json};

use super::{Draft, DraftRefused, State, digest};
use crate::plan::ToPublish;
use crate::revision::Digests;

/// The kind of the entry. Its subject is the draft.
const KIND: &str = "model.revision.published";

/// The one entry of a publication. It says which site revision the draft became, which revision of the draft that was,
/// the digests of both, how many rows of each class it changed, and which subsystems have said that they can take it.
/// `prepared` is `None` when nothing of the node ran that could be asked.
///
/// # Errors
///
/// [`DraftRefused::Entry`].
pub(crate) fn publication(
    what: &ToPublish,
    revision: &Digests,
    prepared: Option<&[&'static str]>,
    (actor, operation, stamp): (&Actor, Option<&'static str>, Stamp),
) -> Result<Entry, DraftRefused> {
    let classes = what.classes();
    let classes = classes
        .iter()
        .map(|(class, count)| (class.code().to_owned(), count.into()));
    let mut body = names(what.draft.revision, revision.revision(), what.changes);
    body.insert("digest".to_owned(), revision.digest().to_string().into());
    body.insert("classes".to_owned(), Value::Object(classes.collect()));
    body.insert("prepared".to_owned(), json!(prepared));
    let entry = Entry::of(Act {
        stamp,
        kind: KIND,
        source: None,
        operation,
        actor: actor.clone(),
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
        ("site_revision", site_revision.into()),
        ("changes", changes.to_string().into()),
    ]
    .map(|(name, value)| (name.to_owned(), value))
    .into_iter()
    .collect()
}

/// A published draft that is not as the entry of its publication says: somebody has altered it, or the disk has. What
/// was published is in the site revision, and not in the changes that this draft has now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAsPublished {
    /// The draft.
    pub draft: DraftId,
    /// The number of the site revision that the draft says it is.
    pub site_revision: u64,
    /// Whether there is an entry at all. The draft is altered in any case.
    pub has_an_entry: bool,
}

impl fmt::Display for NotAsPublished {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            draft,
            site_revision,
            has_an_entry,
        } = self;
        write!(f, "the draft {draft} is not as it was published: ")?;
        if *has_an_entry {
            f.write_str("its changes are not those that the node journal names. ")?;
        } else {
            f.write_str("the node journal has no entry of that. ")?;
        }
        write!(
            f,
            "What was published is in the site revision {site_revision}"
        )
    }
}

/// Holds a published draft against the entry of its publication, and names it when they differ. `None` when they do not,
/// and for a draft that is not published, of which no entry says what it has to be.
///
/// That is a change that is altered, gone, added or in another place, and also another number of the draft or of the
/// site revision. Whether somebody has altered the entry as well, the
/// [check of the journal](kelva_base::journal::check_chain) finds.
///
/// # Errors
///
/// [`DraftRefused`], when the store cannot be read.
pub fn altered_since(
    moment: &Transaction<'_>,
    draft: &Draft,
) -> Result<Option<NotAsPublished>, DraftRefused> {
    let State::Published(site_revision) = draft.state else {
        return Ok(None);
    };
    let sql = "\
SELECT CASE WHEN octet_length(body) <= ?3 THEN body END FROM base_journal
WHERE subject = ?1 AND kind = ?2 ORDER BY sequence DESC LIMIT 1";
    let which = (draft.at.id.to_string(), KIND, LONGEST_BODY as i64);
    let body = moment.query_row(sql, which, |row| Ok(row.get::<_, String>(0).ok()));
    let body = body
        .optional()
        .map_err(|error| journal::SHAPE.why(moment, error))?;
    let has_an_entry = body.is_some();
    let body: Option<Map<String, Value>> = body
        .flatten()
        .and_then(|body| serde_json::from_str(&body).ok());
    let changes = match digest(moment, draft.at.id) {
        Ok(changes) => Some(changes),
        Err(DraftRefused::Altered(_)) => None,
        Err(refused) => return Err(refused),
    };
    let is_the_same = body.zip(changes).is_some_and(|(body, changes)| {
        // The publication has raised its revision by one.
        let mut names =
            names(draft.at.revision.saturating_sub(1), site_revision, changes).into_iter();
        names.all(|(name, value)| body.get(&name) == Some(&value))
    });
    Ok((!is_the_same).then_some(NotAsPublished {
        draft: draft.at.id,
        site_revision,
        has_an_entry,
    }))
}
