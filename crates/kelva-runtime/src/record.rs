//! What names whatever runs: the programs, their revisions, and the bindings.
//!
//! A deployment, a fault event or a case has to say for good what ran. It names the [revision of the
//! program](program::ProgramRevision) by the key of its source, the card that was read by its digest, and the
//! [binding](binding::BindingRevision) by its id. All three are here, and stay as they are.
//!
//! # The tables
//!
//! - `runtime_program` has the programs (record kind: entity). A program has an id of its own. That of a library bundle is
//!   a second name, which only one program has.
//! - `runtime_program_revision` has the CXF source of each revision under its [key](crate::rule::ProgramKey) (record kind:
//!   content revision). So the same bytes are one revision, and the engine has no part in the name.
//! - `runtime_program_engine` has what each version of the engine calls a revision, and `runtime_program_file` the cards
//!   and the vectors that came with its source, each by its digest (both of the record kind append-only log). A library
//!   that corrects a card and leaves the program alone adds a row there.
//! - `runtime_binding` has the bindings in the order in which they were saved, and `runtime_binding_input` the inputs of
//!   each (record kind: content revision).
//!
//! # Nothing is changed
//!
//! There is no function here that changes or removes a row. A change of a program or a binding is another revision.
//!
//! SQLite lets anybody who may write to the file change one all the same. So each row has a digest of what it says, and the
//! source and each file are held against theirs. What does not match is [`Unreadable::Altered`], and nothing of it comes
//! out. A bundle gets a program only when every program is as it was stored, and none is missing that a revision names.
//!
//! Four things are not noticed here. A source, a content id or a file that is gone goes in again with the rule, a source
//! with a second entry in the [journal](crate::journal): its key names the same bytes, so whatever names it is still right.
//! A program that is gone with all its revisions is one that never was, and its bundle gets another one. A binding that is
//! gone is missed only while it is the newest, and not when the count of the bindings was set back with it. And somebody
//! can work the digests out again.
//!
//! # Inside a change
//!
//! Everything here runs in a transaction of the caller, whose [writer](kelva_base::store::Writer) has the tables of
//! [`SHAPES`] and those of the journal. So a program and its binding can be one change: when one of them is refused, give
//! all of it up.
//!
//! The design is the sequence deployment note, `docs/design/sequence-deployment.md` (AIO-31), "What the node stores", and
//! the configuration and identity note, `docs/design/configuration-identity.md` (AIO-17), "Site, node and program
//! identity".

pub mod binding;
pub mod program;

use std::error::Error;
use std::fmt;

use kelva_base::digest::Digest;
use kelva_base::id::{BindingId, EntityId, ProgramId};
use kelva_base::journal::{
    self, Act, Actor, Body, Entry, NotAnEntry, NotAppended, Outcome, Stamp, Subject,
};
use kelva_base::store::{Shape, StoreError};
use rusqlite::Transaction;

use crate::rule::ProgramKey;

/// The tables of the records.
pub const SHAPES: [Shape; 6] = [
    program::PROGRAMS.shape,
    program::REVISIONS.shape,
    program::ENGINES.shape,
    program::FILES.shape,
    binding::BINDINGS.shape,
    binding::INPUTS.shape,
];

/// Who stores something here, and when. The entry in the journal is theirs.
#[derive(Clone, Debug)]
pub struct By {
    /// Who. Nobody checks here whether they may.
    pub actor: Actor,
    /// When.
    pub stamp: Stamp,
}

impl By {
    /// Appends the entry of something that was stored.
    fn append(
        &self,
        change: &Transaction<'_>,
        subject: impl Into<EntityId>,
        others: Vec<Subject>,
        body: impl Body,
    ) -> Result<(), Refused> {
        let entry = Entry::of(Act {
            stamp: self.stamp.clone(),
            source: None,
            operation: None,
            actor: self.actor.clone(),
            subject: Subject::of(subject),
            others,
            outcome: Some(Outcome::Applied),
            body,
        });
        journal::append(change, &entry?)?;
        Ok(())
    }
}

/// One of the records, for an error about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    /// The program with this id.
    Program(ProgramId),
    /// The program of the library bundle with this id.
    ProgramOf(String),
    /// A program whose id nobody can read any more.
    SomeProgram,
    /// The program revision with this key.
    Revision(ProgramKey),
    /// What a version of the engine calls the program revision with this key.
    ContentId(ProgramKey),
    /// A card or a vector file of the program revision with this key.
    File(ProgramKey),
    /// The binding with this id.
    Binding(BindingId),
    /// The binding that was saved last.
    NewestBinding,
}

/// Why a record cannot be read. Nothing of what it says came out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The node store itself, such as a page of it that is malformed.
    Store(StoreError),
    /// The record is not as it was stored: somebody has altered it, or the disk has.
    Altered(Record),
    /// The record was stored, and is not there any more.
    Gone(Record),
}

/// Why a program or a binding was not stored. The change is to be given up then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// A record that is there already cannot be read, whatever the reason. The store may take others all the same.
    Unreadable(Unreadable),
    /// The store does not take the change.
    Store(StoreError),
    /// The source or a file of the program, as this says, has more than [`MAX_FILE`](program::MAX_FILE) bytes.
    TooLong(&'static str),
    /// This is not 1 to 256 visible ASCII characters: the id of the bundle, the content id or the version of the engine.
    NotAWord(&'static str),
    /// What the engine says is about the program with the first key, and the source is the one with the second.
    OtherSource(ProgramKey, ProgramKey),
    /// Another program has the same source, byte for byte.
    SourceOfAnother {
        /// The key of the source.
        key: ProgramKey,
        /// The program that has it.
        program: Box<program::Program>,
    },
    /// This version of the engine has another content id for the source than the one that is stored.
    OtherContentId {
        /// The key of the source.
        key: ProgramKey,
        /// The version of the engine.
        engine_version: String,
    },
    /// The node has no program revision with this key, so nothing can be bound to it.
    NoRevision(ProgramKey),
    /// Another binding was saved after the newest one was read.
    NotTheNewest,
    /// Neither a person saves the binding, nor the node with the digest of its file.
    NoAuthor,
    /// There is a binding with the highest number that there can be.
    NoNumberLeft,
    /// The id is that of a record that is there already. Nothing is written over, whether it says the same or not.
    IdTaken(EntityId),
    /// There can be no entry of it in the journal.
    Entry(NotAnEntry),
    /// The journal does not take the entry.
    Journal(NotAppended),
}

/// Makes an error of another one, which goes into one of its variants.
macro_rules! from {
    ($($of:ty => $error:ident::$variant:ident;)+) => {
        $(impl From<$of> for $error {
            fn from(why: $of) -> Self {
                Self::$variant(why.into())
            }
        })+
    };
}

from! {
    StoreError => Unreadable::Store;
    StoreError => Refused::Store;
    Unreadable => Refused::Unreadable;
    NotAnEntry => Refused::Entry;
    NotAppended => Refused::Journal;
}

impl fmt::Display for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Program(id) => write!(f, "the program {id}"),
            Self::ProgramOf(bundle) => write!(f, "the program of the bundle {bundle:?}"),
            Self::SomeProgram => f.write_str("a program whose id cannot be read"),
            Self::Revision(key) => write!(f, "the program revision {key}"),
            Self::ContentId(key) => write!(f, "a content id of the program revision {key}"),
            Self::File(key) => write!(f, "a card or vector file of the program revision {key}"),
            Self::Binding(id) => write!(f, "the binding {id}"),
            Self::NewestBinding => f.write_str("the newest binding"),
        }
    }
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::Altered(record) => {
                write!(f, "{record} in the node store is not as it was stored")
            }
            Self::Gone(record) => write!(f, "{record} is gone from the node store"),
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(why) => why.fmt(f),
            Self::Store(why) => why.fmt(f),
            Self::TooLong(what) => write!(
                f,
                "the {what} of the program has more than {} bytes",
                program::MAX_FILE
            ),
            Self::NotAWord(what) => {
                write!(f, "the {what} is not 1 to 256 visible ASCII characters")
            }
            Self::OtherSource(identity, source) => write!(
                f,
                "the content id is that of the program {identity}, and the source is that of {source}"
            ),
            Self::SourceOfAnother { key, program } => write!(
                f,
                "the program {} ({}) has the same source already: {key}",
                program.name, program.id
            ),
            Self::OtherContentId {
                key,
                engine_version,
            } => write!(
                f,
                "the engine {engine_version} has another content id for the program {key} than the one that is stored"
            ),
            Self::NoRevision(key) => write!(f, "the node store has no program revision {key}"),
            Self::NotTheNewest => {
                f.write_str("another binding was saved after the newest one was read")
            }
            Self::NoAuthor => f.write_str(
                "a binding is saved by a person, or by the node with the digest of its file",
            ),
            Self::NoNumberLeft => {
                f.write_str("the newest binding in the node store has the highest number of all")
            }
            Self::IdTaken(id) => write!(f, "the node store has a record {id} already"),
            Self::Entry(why) => why.fmt(f),
            Self::Journal(why) => why.fmt(f),
        }
    }
}

impl Error for Unreadable {}

impl Error for Refused {}

/// The key as a digest, to store.
fn digest_of(key: ProgramKey) -> Digest {
    Digest::from_bytes(*key.as_bytes())
}

#[cfg(test)]
pub(crate) mod tests;
