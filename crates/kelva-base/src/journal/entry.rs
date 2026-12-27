//! What an entry says, and what it may be.

use std::error::Error;
use std::fmt;
use std::io;
use std::time::SystemTime;

use serde::Serialize;

use super::actor::Actor;
use super::bytes::{COVERED, Value};
use super::kinds::Body;
use super::stamp::{Stamp, micros};
use crate::id::{EntityId, EntityKind, ID_LEN};

/// The most bytes that a body has as it is stored. The owner of a bigger record stores it, and the entry names it.
pub const LONGEST_BODY: usize = 16_384;

/// The most ids that an entry names beside its subject. An act that touches more names the record that lists them.
pub const MOST_OTHERS: usize = 1_024;

/// The most bytes that the id of a [`Subject`] has, and its kind has fewer: the id of a [part](Subject::part) with the
/// highest number.
pub(super) const LONGEST_SUBJECT: usize = ID_LEN + "/18446744073709551615".len();

/// Something that happened, or that somebody did. [`Entry::of`] makes the entry of it. What happened is said by the type
/// of its body, which is that of one [kind](Body::KIND).
///
/// What is an [`Option`] here may be missing in an entry, and nothing else. A missing thing is never written as an
/// empty text.
///
/// Its debug form has no body and no name of a person, like that of an [`Entry`].
#[derive(Clone)]
pub struct Act<B> {
    /// When it happened.
    pub stamp: Stamp,
    /// What the device or the sender says when it was, if it says so. Nothing is ordered by it.
    pub source: Option<SystemTime>,
    /// The name of the API's operation when a call caused it, such as `points.command`.
    pub operation: Option<&'static str>,
    /// Who acted.
    pub actor: Actor,
    /// What it was about.
    pub subject: Subject,
    /// Everything else that it touched, in any order. An id counts once, and not when it is that of `subject`.
    pub others: Vec<Subject>,
    /// What came of it. `None` for a fact that nobody could refuse.
    pub outcome: Option<Outcome>,
    /// What else there is to say, as the type that this kind has for it. It is written as JSON.
    ///
    /// JSON has no NaN and no infinity, and a number that is one is written as `null` without an error. So write a
    /// value of a point as its tagged text, like every other table does.
    pub body: B,
}

/// What an entry is about: a record with an id, or one that is reached only through its parent.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Subject {
    id: Box<str>,
    kind: Box<str>,
}

impl Subject {
    /// The entity with this id.
    #[must_use]
    pub fn of(id: impl Into<EntityId>) -> Self {
        let id = id.into();
        Self {
            id: id.to_string().into(),
            kind: word_of(id.kind()).into(),
        }
    }

    /// The record with this number under `parent`, which has no id of its own: `fc_.../3` for the third episode of
    /// a fault case.
    #[must_use]
    pub fn part(parent: impl Into<EntityId>, number: u64, kind: PartKind) -> Self {
        Self {
            id: format!("{}/{number}", parent.into()).into(),
            kind: kind.code().into(),
        }
    }

    /// One from a row of the store.
    pub(super) fn as_stored(id: String, kind: String) -> Self {
        Self {
            id: id.into(),
            kind: kind.into(),
        }
    }

    /// Whether this build knows its kind, and the id is one of that kind in its one spelling.
    pub(super) fn is_known(&self) -> bool {
        let Some((parent, number)) = self.id.split_once('/') else {
            let id = self.id.parse::<EntityId>();
            return id.is_ok_and(|id| *self.kind == *word_of(id.kind()));
        };
        let is_its_spelling = |parsed: u64| parsed.to_string() == number;
        parent.parse::<EntityId>().is_ok()
            && number.parse().is_ok_and(is_its_spelling)
            && PartKind::ALL.iter().any(|kind| kind.code() == &*self.kind)
    }

    /// Its id as text.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What it is, in one word.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }
}

/// Makes the kinds of the table below, so that the list by which an entry is read has every one of them.
macro_rules! part_kinds {
    ($($(#[$says:meta])+ $kind:ident $code:literal;)+) => {
        /// What a record is that has no id of its own. This is the one list of them, and their words stay for good, as
        /// those of the ids do: whoever needs another one adds it to the table in this file.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum PartKind {
            $($(#[$says])+ $kind,)+
        }

        impl PartKind {
            const ALL: &[Self] = &[$(Self::$kind),+];

            /// Its one spelling in the store.
            #[must_use]
            pub const fn code(self) -> &'static str {
                match self {
                    $(Self::$kind => $code,)+
                }
            }
        }
    };
}

part_kinds! {
    /// One time that a fault was there, of a fault case.
    FaultEpisode "fault_episode";
}

/// The word for a kind of the register: its name, with `_` between the parts.
fn word_of(kind: EntityKind) -> String {
    kind.name().replace(' ', "_")
}

/// What came of an act that could be refused. A reason is one word of an enumeration that the store, the API and the
/// exports share, such as `out_of_range`. Whoever acts has it as a word of the program, and an entry that was read has a
/// text of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome<Reason = &'static str> {
    /// It took effect.
    Applied,
    /// It was done, and something stronger decides.
    Shadowed,
    /// It was refused, for this reason.
    Refused(Reason),
    /// It was tried and did not work, for this reason.
    Failed(Reason),
    /// Nobody knows.
    Unknown,
}

impl<Reason> Outcome<Reason> {
    const fn code(&self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Shadowed => "shadowed",
            Self::Refused(_) => "refused",
            Self::Failed(_) => "failed",
            Self::Unknown => "unknown",
        }
    }

    const fn reason(&self) -> Option<&Reason> {
        match self {
            Self::Refused(reason) | Self::Failed(reason) => Some(reason),
            Self::Applied | Self::Shadowed | Self::Unknown => None,
        }
    }
}

impl Outcome<Box<str>> {
    /// The one with this code and this reason. `None` when there is no such one.
    pub(super) fn of_columns(code: &str, reason: Option<&str>) -> Option<Self> {
        let is_it = |outcome: &Self| outcome.code() == code;
        match reason {
            None => {
                let without = [Self::Applied, Self::Shadowed, Self::Unknown];
                without.into_iter().find(is_it)
            }
            Some(reason) if is_word(reason) => {
                let with = [Self::Refused(reason.into()), Self::Failed(reason.into())];
                with.into_iter().find(is_it)
            }
            Some(_) => None,
        }
    }
}

/// An entry that the journal takes. Everything about it was checked, so only the store can keep it out.
///
/// Its debug form has no body and no name of a person.
#[derive(Clone)]
pub struct Entry {
    stamp: Stamp,
    kind: &'static str,
    source_utc_us: Option<i64>,
    operation: Option<&'static str>,
    actor: Actor,
    subject: Subject,
    /// In the order of their ids, each once.
    others: Vec<Subject>,
    outcome: Option<Outcome>,
    body: String,
}

impl Entry {
    /// The entry of `act`. Make it before the transaction begins, unless it says what only the transaction can tell.
    ///
    /// # Errors
    ///
    /// [`NotAnEntry`]. Give the change up that the entry belongs to, and no other. A release, an expiry or a stop
    /// goes to the equipment all the same.
    pub fn of<B: Body>(act: Act<B>) -> Result<Self, NotAnEntry> {
        let kind = B::KIND.name();
        let Act {
            stamp,
            source,
            operation,
            actor,
            subject,
            mut others,
            outcome,
            body,
        } = act;
        let no_code = |what| NotAnEntry::NoCode { kind, what };
        if !operation.is_none_or(is_dotted) {
            return Err(no_code("operation"));
        }
        if !{ outcome.as_ref().and_then(Outcome::reason) }.is_none_or(|reason| is_word(reason)) {
            return Err(no_code("reason"));
        }
        others.retain(|other| other.id != subject.id);
        // The ids are ASCII, and their order is that of their bytes.
        others.sort_unstable();
        others.dedup_by(|one, other| one.id == other.id);
        within(kind, Cap::Others, others.len())?;
        Ok(Self {
            stamp,
            kind,
            source_utc_us: source.map(micros),
            operation,
            actor,
            subject,
            others,
            outcome,
            body: json(kind, &body)?,
        })
    }

    /// About how many bytes it has: those of everything in it that can be long.
    pub(crate) fn bytes(&self) -> usize {
        let others = self.others.iter();
        let others: usize = others.map(|other| other.id.len() + other.kind.len()).sum();
        self.body.len() + others
    }

    /// The columns that the hash covers, in the order of the table.
    pub(super) fn columns<'a>(
        &'a self,
        sequence: i64,
        previous_hash: &'a [u8; 32],
        is_late: bool,
    ) -> [Value<'a>; COVERED] {
        let Stamp {
            at_utc_us,
            clock_trusted,
            start,
            boot,
            boot_ns,
        } = &self.stamp;
        let [actor_kind, actor, name, sponsor, session, origin, known] = self.actor.columns();
        [
            sequence.into(),
            previous_hash.into(),
            (*at_utc_us).into(),
            is_late.into(),
            (*clock_trusted).into(),
            (*start).into(),
            boot.as_str().into(),
            (*boot_ns).into(),
            self.source_utc_us.into(),
            self.kind.into(),
            self.operation.into(),
            actor_kind,
            actor,
            name,
            sponsor,
            session,
            origin,
            known,
            self.subject.id().into(),
            self.subject.kind().into(),
            self.outcome.as_ref().map(Outcome::code).into(),
            self.outcome
                .as_ref()
                .and_then(Outcome::reason)
                .copied()
                .into(),
            self.body.as_str().into(),
        ]
    }

    /// The rows of the side table, in the order of the bytes of their ids.
    pub(super) fn others(&self) -> &[Subject] {
        &self.others
    }
}

impl<B: Body> fmt::Debug for Act<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown(f, "Act", B::KIND.name(), &self.stamp, &self.subject)
    }
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown(f, "Entry", self.kind, &self.stamp, &self.subject)
    }
}

/// What may go into a line of the log.
fn shown(
    f: &mut fmt::Formatter<'_>,
    name: &str,
    kind: &str,
    stamp: &Stamp,
    subject: &Subject,
) -> fmt::Result {
    f.debug_struct(name)
        .field("kind", &kind)
        .field("stamp", stamp)
        .field("subject", subject)
        .finish_non_exhaustive()
}

/// Whether `text` is three words with a dot between each two.
pub(super) const fn is_kind(text: &str) -> bool {
    matches!(words(text), Some(3))
}

/// Whether `text` is words with a dot between each two.
pub(super) const fn is_dotted(text: &str) -> bool {
    words(text).is_some()
}

const fn is_word(text: &str) -> bool {
    matches!(words(text), Some(1))
}

/// How many words `text` is, with a dot between each two. One has lower-case letters, digits and `_`, and begins with a
/// letter. `None` when it is anything else.
const fn words(text: &str) -> Option<usize> {
    let text = text.as_bytes();
    let (mut at, mut words, mut is_inside) = (0, 0, false);
    while at < text.len() {
        match text[at] {
            b'a'..=b'z' if !is_inside => (words, is_inside) = (words + 1, true),
            b'a'..=b'z' | b'0'..=b'9' | b'_' if is_inside => {}
            b'.' if is_inside => is_inside = false,
            _ => return None,
        }
        at += 1;
    }
    if is_inside { Some(words) } else { None }
}

fn within(kind: &'static str, cap: Cap, found: usize) -> Result<(), NotAnEntry> {
    if found > cap.most() {
        return Err(NotAnEntry::TooBig { kind, cap, found });
    }
    Ok(())
}

/// The text of `body`, which never takes more memory than the longest one.
pub(super) fn json(kind: &'static str, body: &impl Serialize) -> Result<String, NotAnEntry> {
    let mut written = Bounded::default();
    let done = serde_json::to_writer(&mut written, body);
    done.map_err(|_| NotAnEntry::NoJson(kind))?;
    within(kind, Cap::Body, written.length)?;
    String::from_utf8(written.text).map_err(|_| NotAnEntry::NoJson(kind))
}

/// Keeps the beginning of what is written, and counts all of it.
#[derive(Default)]
struct Bounded {
    text: Vec<u8>,
    length: usize,
}

impl io::Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.length = self.length.saturating_add(bytes.len());
        let room = LONGEST_BODY - self.text.len();
        self.text.extend_from_slice(&bytes[..bytes.len().min(room)]);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What an entry may have only so much of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    /// The bytes of its body: [`LONGEST_BODY`].
    Body,
    /// The ids beside its subject: [`MOST_OTHERS`].
    Others,
}

impl Cap {
    /// How much it may have.
    #[must_use]
    pub const fn most(self) -> usize {
        match self {
            Self::Body => LONGEST_BODY,
            Self::Others => MOST_OTHERS,
        }
    }
}

/// Why there is no entry of an act. It is not an error of the store, and trying again changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAnEntry {
    /// It has more than an entry may have.
    TooBig {
        /// The kind of the entry.
        kind: &'static str,
        /// Of what.
        cap: Cap,
        /// How much there was.
        found: usize,
    },
    /// What is a word of an enumeration is not written as one.
    NoCode {
        /// The kind of the entry.
        kind: &'static str,
        /// The column that would hold it.
        what: &'static str,
    },
    /// The body of an entry of this kind cannot be written as JSON.
    NoJson(&'static str),
}

impl fmt::Display for NotAnEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooBig { kind, cap, found } => {
                let of_what = match cap {
                    Cap::Body => "bytes in its body",
                    Cap::Others => "ids beside its subject",
                };
                let most = cap.most();
                write!(
                    f,
                    "an entry {kind} of the node journal has {found} {of_what}, and at most {most} are taken"
                )
            }
            Self::NoCode { kind, what } => {
                write!(
                    f,
                    "the {what} of an entry {kind} of the node journal is no code"
                )
            }
            Self::NoJson(kind) => write!(
                f,
                "the body of an entry {kind} of the node journal cannot be written as JSON"
            ),
        }
    }
}

impl Error for NotAnEntry {}
