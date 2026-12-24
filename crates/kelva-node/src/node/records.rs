//! What the store has of the rule that runs: its program, the revision of that, and the binding to the points.
//!
//! The [start](super::start) stores all three before the rule runs a frame. So what the rule says can be held against its
//! records for good. They are one change, of which nothing is stored when the store refuses a part of it. When the store has
//! the same from an earlier start already, nothing is added.
//!
//! A store that does not take them refuses the start. One in which a record is damaged does not, because the claims from
//! before need a node that runs:
//!
//! - **The newest binding cannot be read.** Nobody can say whether it is the one of the file, so another one is saved, and the
//!   rule runs.
//! - **What the store has of the program cannot be read.** Nobody could say later what ran. Nothing is stored, and the rule is
//!   [parked](kelva_runtime::frame::Parked::ProgramUnreadable) until a start can read it.
//!
//! Either way the damaged record stays as it is, and the log names it.
//!
//! The design is the sequence deployment note, `docs/design/sequence-deployment.md` (AIO-31), "What the node stores".

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use kelva_base::clock::Clock;
use kelva_base::digest::Digest;
use kelva_base::id::EquipmentId;
use kelva_base::journal::{Actor, SHAPE, SUBJECT_SHAPE, Stamps};
use kelva_base::store::{ChangeError, Store, StoreError, open_to_read};
use kelva_runtime::author::Author;
use kelva_runtime::binding::InputBinding;
use kelva_runtime::record::binding::{
    BindingContent, ChosenInput, Found, InForce, Newest, NotABinding, save_if_new,
};
use kelva_runtime::record::program::{LibraryRule, take_in};
use kelva_runtime::record::{By, Refused, SHAPES, Unreadable};
use kelva_runtime::rule::FaultRule;
use tracing::field::display;
use tracing::{error, info};

use super::journal::{Journal, fresh_id};
use crate::configuration::Configuration;

/// What a start stores of its rule, and what it takes to store it.
pub(super) struct Records {
    rule: Arc<FaultRule>,
    equipment: EquipmentId,
    inputs: Vec<InputBinding>,
    /// The digest of the node file. Whoever wrote the file chose each point and saves the binding.
    node_file: Digest,
    /// The node, which does it for them.
    by: Actor,
    stamps: Stamps,
}

/// How the records are after the start has stored them.
#[derive(Debug)]
pub(super) struct Stored {
    /// The binding that counts. Or why what the store has of the program cannot be read: then nothing was stored.
    binding: Result<InForce, Unreadable>,
    /// Why the binding that was the newest until now cannot be read.
    damaged: Option<Unreadable>,
}

/// Why the store does not have what the rule runs with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRecorded {
    /// The operating system gives no random numbers for an id.
    NoId,
    /// The library of this build does not have the rule with this id.
    NoRule(String),
    /// What the file says of the inputs makes no binding.
    Binding(NotABinding),
    /// The tables cannot be opened.
    Store(StoreError),
    /// The change is not stored, or nobody knows whether it is.
    Change(ChangeError<Refused>),
}

impl Records {
    /// Those of the rule in `configuration`, which the start of `journal` stores.
    pub(super) fn of(configuration: &Configuration, journal: &Journal) -> Self {
        Self {
            rule: Arc::clone(configuration.rule()),
            equipment: configuration.equipment(),
            inputs: configuration.inputs().to_vec(),
            node_file: configuration.file(),
            by: journal.node(),
            stamps: journal.stamps(),
        }
    }

    /// Stores what `store` does not have yet. `file` is its path, and `clock` that of the node.
    ///
    /// It blocks, and waits for a store that is busy.
    ///
    /// # Errors
    ///
    /// [`NotRecorded`]. The rule may not run then.
    pub(super) fn store(
        self,
        store: &Store,
        file: &Path,
        clock: &Clock,
    ) -> Result<Stored, NotRecorded> {
        let identity = self.rule.identity();
        let bundle = open_control_library::bundle(self.rule.id());
        let bundle = bundle.ok_or_else(|| NotRecorded::NoRule(self.rule.id().to_owned()))?;
        let rule = LibraryRule::of(bundle, identity);
        let rule = rule.map_err(|why| NotRecorded::Change(ChangeError::NotStored(why)))?;
        let chosen_by = Author::NodeFile(self.node_file);
        let inputs = self.inputs.into_iter().map(|binding| ChosenInput {
            binding,
            chosen_by: chosen_by.clone(),
        });
        let content = BindingContent::new(identity.key, self.equipment, inputs)?;
        let program = fresh_id(clock).ok_or(NotRecorded::NoId)?;
        let binding = fresh_id(clock).ok_or(NotRecorded::NoId)?;

        // Before the change, which could take nothing any more once it has met a page that is malformed.
        let newest = Newest::read(&mut open_to_read(file, &SHAPES)?);
        let damaged = match newest.found() {
            Found::Unreadable(why) => Some(why.clone()),
            Found::Nothing | Found::This(_) => None,
        };
        let mut writer = store.writer(&[&SHAPES[..], &[SHAPE, SUBJECT_SHAPE]].concat())?;
        let stored = writer.change(|change| {
            let by = By {
                actor: self.by,
                stamp: self.stamps.now(),
            };
            take_in(change, &rule, program, &by)?;
            save_if_new(change, newest, &content, Some(self.node_file), binding, &by)
        });
        let binding = match stored {
            Ok(binding) => Ok(binding),
            Err(ChangeError::NotStored(Refused::Unreadable(why))) => Err(why),
            Err(why) => return Err(NotRecorded::Change(why)),
        };
        Ok(Stored { binding, damaged })
    }
}

impl Stored {
    /// Says in the log what is new and what is damaged. True when the rule may run.
    pub(super) fn tell(&self) -> bool {
        let new = self.binding.as_ref().ok().filter(|binding| binding.is_new);
        let new = new.map(|binding| display(binding.id));
        if let Some(why) = &self.damaged {
            error!(error = %why, saved_instead = new, "the newest binding in the store cannot be read");
        } else if let Some(binding) = new {
            info!(%binding, "the store has a new binding of the fault rule");
        }
        if let Err(why) = &self.binding {
            error!(error = %why, "what the store has of the fault rule's program cannot be read");
        }
        self.binding.is_ok()
    }
}

impl From<NotABinding> for NotRecorded {
    fn from(why: NotABinding) -> Self {
        Self::Binding(why)
    }
}

impl From<StoreError> for NotRecorded {
    fn from(why: StoreError) -> Self {
        Self::Store(why)
    }
}

impl fmt::Display for NotRecorded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoId => f.write_str("the operating system gives no random numbers for an id"),
            Self::NoRule(id) => write!(f, "this build has no rule {id:?}"),
            Self::Binding(why) => why.fmt(f),
            Self::Store(why) => why.fmt(f),
            Self::Change(why) => why.fmt(f),
        }
    }
}

impl Error for NotRecorded {}
