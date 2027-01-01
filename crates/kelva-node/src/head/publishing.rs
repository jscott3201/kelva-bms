//! The steps of a start that write: what earlier starts have left goes, a draft is filled, and it is published.

use std::fmt;
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::digest::Digest;
use kelva_base::id::ServiceId;
use kelva_base::journal::{NodeService, Stamps, Who};
use kelva_base::store::{Store, Writer};
use kelva_drivers::bacnet::STACK_COMMIT;
use kelva_model::draft::filling::{Filled, FilledBy, Filler, Filling};
use kelva_model::draft::{AllDiscarded, By, DraftRef, Source, discard_all_of};
use kelva_model::plan::Plan;
use kelva_model::publish::{PublishedBy, Publisher, Request, Subsystems};
use kelva_model::revision::Build;
use kelva_model::rows::Difference;
use open_control_library::{ENGINE_PIN, LIBRARY_COMMIT};

use super::{NoHead, Published, TABLES};
use crate::node::fresh_id;

/// What each draft of the node file is called. The words of its site revision begin with it too.
const TITLE: &str = "Node file";

/// How long each change waits while another program keeps the store busy. To fill a draft takes four of them at most: the
/// opening, two calls for the largest file, and the look at what is left when the last one did not come through. So a step,
/// which has 20 s, keeps 8 s of them for the work itself.
pub(crate) const LONGEST_WAIT: Duration = Duration::from_secs(3);

/// The node file as the one who changes the site, at a start that was counted.
#[derive(Clone, Debug)]
pub struct NodeFile {
    /// The id that this site [has for the service](NodeService::id).
    pub id: ServiceId,
    /// The digest of the bytes of the file.
    pub digest: Digest,
    /// Those of this start.
    pub stamps: Stamps,
    /// The clock that the stamps read.
    pub clock: Clock,
}

impl NodeFile {
    fn acts(&self) -> By {
        let (service, id) = (NodeService::NodeFile, self.id);
        By {
            actor: Who::Service { service, id }.into(),
            stamp: self.stamps.now(),
            operation: None,
        }
    }
}

/// A store without an open draft of the node file. Only from here a new one is filled. Its debug form does not show where the
/// store is.
#[must_use = "the node file is not published yet"]
pub struct Cleared {
    file: NodeFile,
    store: Store,
    writer: Writer,
    discarded: AllDiscarded,
}

impl fmt::Debug for Cleared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cleared")
            .field("file", &self.file.digest)
            .field("discarded", &self.discarded)
            .finish_non_exhaustive()
    }
}

impl Cleared {
    /// Discards every open draft that an earlier start has left, whole or not. This belongs to each start, also to one that
    /// has nothing to publish.
    ///
    /// # Errors
    ///
    /// [`NoHead::NotDiscarded`].
    pub fn of(store: &Store, file: NodeFile) -> Result<Self, NoHead> {
        let mut writer = store
            .writer(&TABLES)
            .map_err(|error| NoHead::NotOpened(error.into()))?;
        writer.wait_at_most(LONGEST_WAIT);
        let by = file.acts();
        let discarded = writer.change(|change| discard_all_of(change, NodeService::NodeFile, &by));
        Ok(Self {
            discarded: discarded.map_err(NoHead::NotDiscarded)?,
            store: store.clone(),
            writer,
            file,
        })
    }

    /// What was discarded, and how many drafts are there that nobody can discard or publish.
    pub const fn discarded(&self) -> AllDiscarded {
        self.discarded
    }

    /// Fills a new draft with this difference. `None` when nothing differs: the head says what the file does.
    ///
    /// # Errors
    ///
    /// [`NoHead`]. The next start discards what is left of the draft.
    pub fn fill(mut self, difference: Difference) -> Result<Option<WholeDraft>, NoHead> {
        let changes = difference.rows().len();
        if changes == 0 {
            return Ok(None);
        }
        let id = fresh_id(&self.file.clock).ok_or(NoHead::NoId)?;
        let (by, writer) = (self.file.acts(), &mut self.writer);
        let mark = Filling {
            by: FilledBy::NodeFile,
            changes,
        };
        let filler = Filler::open(writer, id, TITLE, mark, difference.read_in(), &by);
        let mut filled = Filled::Partly(filler.map_err(NoHead::NotFilled)?);
        for call in difference.calls() {
            let Filled::Partly(filler) = filled else {
                return Err(NoHead::NotAsWorkedOut);
            };
            let added = filler.add(writer, &call, Source::Node, &by);
            filled = added.map_err(NoHead::NotFilled)?;
        }
        let Filled::Whole(draft) = filled else {
            return Err(NoHead::NotAsWorkedOut);
        };
        Ok(Some(WholeDraft {
            file: self.file,
            store: self.store,
            difference,
            draft,
        }))
    }
}

/// The draft that this start has filled, and nobody has published yet. Its debug form does not show where the store is.
#[must_use = "the node file is not published yet"]
pub struct WholeDraft {
    file: NodeFile,
    store: Store,
    difference: Difference,
    draft: DraftRef,
}

impl fmt::Debug for WholeDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WholeDraft")
            .field("file", &self.file.digest)
            .field("draft", &self.draft)
            .field("changes", &self.difference.rows().len())
            .finish_non_exhaustive()
    }
}

impl WholeDraft {
    /// Publishes it, and gives the new head with what has changed.
    ///
    /// Nothing of the node runs yet, so nobody is asked whether they can take it. Before that the plan of the draft is held
    /// against what this start has worked out, on the same head. So what somebody else has put into the draft or into the head
    /// since is not published as the node file's.
    ///
    /// Between that look and the publication somebody else can still publish something. The publisher puts the rows of the file
    /// on top of it, unless both change the same one. The site is another one then than this start has worked out, with
    /// another time zone for example, and nothing may run by either.
    ///
    /// # Errors
    ///
    /// [`NoHead`]. Nothing is published then, but for [`NoHead::NotAlone`], and for a [`NoHead::NotPublished`] that says that
    /// nobody knows. The next start goes by what is on the disk.
    pub fn publish(self) -> Result<Published, NoHead> {
        let NodeFile {
            id,
            digest,
            stamps,
            clock,
        } = self.file;
        let publisher = Publisher::new(
            &self.store,
            Subsystems::NothingRuns,
            clock,
            stamps,
            this_build(),
        );
        let publisher = publisher.map_err(NoHead::NotOpened)?;
        let not_published = |why| NoHead::NotPublished(Box::new(why));
        let plan = publisher.plan(self.draft.id).map_err(not_published)?.plan;
        if !is_of(&plan, self.draft, &self.difference) {
            return Err(NoHead::NotAsWorkedOut);
        }
        let published = publisher.publish(&Request {
            plan: plan.token,
            by: PublishedBy::NodeFile { id, digest },
            summary: &summary(&self.difference),
            operation: None,
        });
        let head = published.map_err(not_published)?.revision;
        // The number after the head that all of this was worked out on.
        if head.revision() != self.difference.read_in().unwrap_or(0) + 1 {
            return Err(NoHead::NotAlone);
        }
        Ok(Published::of(head, &self.difference))
    }
}

/// Whether the plan is of this draft as this start has left it, on the head that the difference is held against, and gives
/// the same rows the same values.
fn is_of(plan: &Plan, draft: DraftRef, difference: &Difference) -> bool {
    let head = plan.token.head.map(|head| head.revision);
    let rows = plan.rows.iter().zip(difference.rows());
    plan.token.draft == draft
        && head == difference.read_in()
        && plan.rows.len() == difference.rows().len()
        && rows
            .into_iter()
            .all(|(planned, wanted)| planned.row == wanted.row && planned.after == wanted.after)
}

/// What the site revision changes, in one line of a few words. The rows themselves are in the plan and in the log.
fn summary(difference: &Difference) -> String {
    let count = |is: fn(bool, bool) -> bool| {
        let rows = difference.rows().iter();
        rows.filter(|it| is(it.before.is_some(), it.after.is_some()))
            .count()
    };
    let new = count(|before, _| !before);
    let changed = count(|before, after| before && after);
    let removed = count(|_, after| !after);
    format!("{TITLE}: {new} new, {changed} changed and {removed} removed rows")
}

/// This build, for the site revision that it has checked. The library does not know its own commit in every build.
fn this_build() -> Build {
    let pins = [
        ("engine", Some(ENGINE_PIN)),
        ("library", LIBRARY_COMMIT),
        ("bacnet", Some(STACK_COMMIT)),
    ];
    let pins = pins
        .into_iter()
        .filter_map(|(name, pin)| Some((name.to_owned(), pin?.to_owned())));
    Build {
        node_version: env!("CARGO_PKG_VERSION").to_owned(),
        pins: pins.collect(),
    }
}
