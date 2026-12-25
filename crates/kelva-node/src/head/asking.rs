//! Who has changed something of the head last, for a start that cannot wait for the answer for as long as it can take.
//!
//! The answer is in the revisions before the head, and [there can be thousands](kelva_model::revision::MOST_TEXT_BACK). A
//! step of a start that takes too long ends the start, and the next one would end in the same way: the same file, store and
//! build would run on one day and not on another. So no question refuses a start. Whoever gets no answer goes on as when
//! nobody can say.
//!
//! **In one case the start ends all the same.** A time zone that this node cannot use is replaced when the file is known to have
//! set it. Without an answer it stays, and a setting that is wrong [refuses the start](super::work_out). So that refusal says
//! why nobody could say, and that another start asks again.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::time::Duration;

use kelva_base::store::{Store, StoreError};
use kelva_model::revision::{ChangedBy, Digests, LastChange, last_changes};
use kelva_model::rows::{HeadRows, RowId};
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use super::TABLES;
use crate::configuration::{Configuration, time_zone_row};

/// How long a start waits for one answer: half of what it has for a step at the disk.
pub const LONGEST_QUESTION: Duration = Duration::from_secs(10);

/// Who has changed each of these rows last, up to the revision with these digests.
///
/// The question has a thread and a connection of its own and only reads, so nobody who writes waits for it. It goes on after
/// the start has given it up, until it has its answer or the process ends.
///
/// # Errors
///
/// [`NobodySays`]. Whoever asks goes on as with [`ChangedBy::NobodyCanSay`](kelva_model::revision::ChangedBy::NobodyCanSay),
/// and says why.
pub async fn who_changed(
    store: &Store,
    head: &Digests,
    rows: Vec<RowId>,
) -> Result<BTreeMap<RowId, LastChange>, NobodySays> {
    let (store, head) = (store.clone(), head.clone());
    let question = move || {
        let mut writer = store.writer(&TABLES)?;
        writer.read(|moment| {
            let answers = last_changes(moment, &head, &rows)?;
            let answers = answers.into_iter().map(|(row, last)| (row.clone(), last));
            Ok(answers.collect())
        })
    };
    match timeout(LONGEST_QUESTION, spawn_blocking(question)).await {
        Ok(Ok(answers)) => answers.map_err(NobodySays::Store),
        Ok(Err(_)) => Err(NobodySays::Failed),
        Err(_) => Err(NobodySays::TookTooLong),
    }
}

/// Who has set the time zone of the site. `None` when that decides nothing: when the file names no zone, when the head has
/// none, and when both have the same one.
///
/// So only a start with another zone in the file than in the head asks at all.
///
/// # Errors
///
/// [`NobodySays`]. The zone of the head stays then, as with `None` for
/// [`Wanted::of`](crate::configuration::Wanted::of), and the start says why.
pub async fn who_set_the_zone(
    store: &Store,
    file: &Configuration,
    head: &HeadRows,
) -> Result<Option<LastChange>, NobodySays> {
    let row = time_zone_row();
    let (Some(of_the_file), Some(digests), Some(of_the_site)) = (
        file.site().time_zone(),
        head.digests(),
        head.rows().get(&row),
    ) else {
        return Ok(None);
    };
    // As a whole: a row with the same zone and something wrong beside it is to be replaced when it is the file's.
    let is_the_same = of_the_site.len() == 1
        && of_the_site.get("value").and_then(|it| it.as_str()) == Some(of_the_file.as_str());
    if is_the_same {
        return Ok(None);
    }
    let answers = who_changed(store, digests, vec![row.clone()]).await?;
    Ok(answers.get(&row).copied())
}

/// Why nobody can say who has made a change that is in the store.
pub(super) const ALTERED: &str =
    "what the store has of that change was altered, or it was too many changes ago";

/// Why the time zone of the site stays, although the node file names another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZoneStays {
    /// Somebody else than the node file has set it.
    SomebodyElse,
    /// Nobody can say who has set it, and no later start will.
    NobodyCanSay,
    /// This start got no answer, and the next one asks again.
    NoAnswer(NobodySays),
}

impl ZoneStays {
    /// By what [`who_set_the_zone`] has said. `None` when nobody was asked, and when the zone is that of the node file, which
    /// takes its place.
    pub(super) fn of(set: &Result<Option<LastChange>, NobodySays>) -> Option<Self> {
        match set {
            Ok(None) => None,
            Ok(Some(LastChange { by, .. })) => match by {
                ChangedBy::NodeFile(_) => None,
                ChangedBy::SomebodyElse => Some(Self::SomebodyElse),
                ChangedBy::NobodyCanSay => Some(Self::NobodyCanSay),
            },
            Err(why) => Some(Self::NoAnswer(why.clone())),
        }
    }
}

impl fmt::Display for ZoneStays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const NOBODY: &str = "nobody can say who has set that of the site";
        match self {
            Self::SomebodyElse => f.write_str("somebody else has set that of the site"),
            Self::NobodyCanSay => write!(f, "{NOBODY}, because {ALTERED}"),
            Self::NoAnswer(why) => write!(f, "{NOBODY}: {why}"),
        }
    }
}

/// Why a start goes on without an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NobodySays {
    /// It took longer than [`LONGEST_QUESTION`].
    TookTooLong,
    /// The store does not give what is needed for it.
    Store(StoreError),
    /// Looking for it has failed, which is a mistake in the node.
    Failed,
}

impl fmt::Display for NobodySays {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TookTooLong => write!(
                f,
                "it takes longer than {} s to look for it in the site revisions",
                LONGEST_QUESTION.as_secs()
            ),
            Self::Store(error) => error.fmt(f),
            Self::Failed => f.write_str("the node failed while it looked for it"),
        }
    }
}

impl Error for NobodySays {}
