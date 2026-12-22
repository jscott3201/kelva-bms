//! An entry as it is given back.

use std::fmt;
use std::time::{Duration, SystemTime};

use super::actor::Actor;
use super::bytes::Value;
use super::check::Stored;
use super::entry::{Outcome, Subject, is_dotted, is_kind};
use super::stamp::time_of;
use crate::clock::{BootId, MonotonicTime};

/// An entry that was read out of the journal, after its hash was worked out and found right.
///
/// The hash says that nothing was altered on its own. It does not say that a node wrote the entry: whoever can write to
/// the file can work out a hash too. So each field has the type and the form of its own that
/// [`Entry::of`](super::Entry::of) gives it, and more than that was not looked at. Expect a [body](Self::body) that does
/// not parse, and [others](Self::others) that have the subject among them.
///
/// An entry with a word that this build does not know is not given, where the word is of a closed list of this crate: the
/// kind of a subject, a node service, an outcome. The [kind](Self::kind) of the entry is a text, because each crate has
/// the list of its own kinds.
///
/// Its debug form has no body and no name of a person, like that of an [`Entry`](super::Entry).
#[derive(Clone, PartialEq, Eq)]
pub struct StoredEntry {
    /// Its number. Order is by it and by nothing else.
    pub sequence: u64,
    /// The time of day that the node had when it happened, in whole microseconds. A clock can be set, so an entry can
    /// have an earlier one than the entry before it.
    pub civil: SystemTime,
    /// Whether that time was trusted.
    pub clock_trusted: bool,
    /// The run of the boot clock that [`monotonic`](Self::monotonic) belongs to. Compare it before the times.
    pub boot: BootId,
    /// When it happened by the boot clock.
    pub monotonic: MonotonicTime,
    /// Whether it was stored after it happened, and not with it. Its number is that of the time when it was stored.
    pub recorded_late: bool,
    /// The number of the start of the node in which it happened. `None` when no node ran.
    pub start: Option<u64>,
    /// Whether it is the first entry of its [`start`](Self::start): the nearest entry before it that has a start and can
    /// be read has another one. An entry without a start never is.
    ///
    /// It can also be so for a later entry of the same start: when too many entries right before it cannot be read or
    /// have no start, or when the disk gives an error for one of them. So whoever begins anew at a start may do so twice
    /// for one, and never misses one.
    pub is_first_of_start: bool,
    /// When it was by the device or the sender, in whole microseconds, if one said so.
    pub source: Option<SystemTime>,
    /// What happened, as `<crate>.<thing>.<what happened>`.
    pub kind: Box<str>,
    /// The name of the API's operation when a call caused it.
    pub operation: Option<Box<str>>,
    /// Who acted.
    pub actor: Actor,
    /// What it was about.
    pub subject: Subject,
    /// What it touched beside its subject, in the order of the ids, each once.
    pub others: Vec<Subject>,
    /// What came of it. `None` for a fact that nobody could refuse.
    pub outcome: Option<Outcome<Box<str>>>,
    /// What else there is to say, in the letters in which it was stored. A node writes JSON, in the shape that the kind
    /// had in its build. So whoever reads it expects another shape than that of today, and a text that is no JSON.
    pub body: Box<str>,
}

impl StoredEntry {
    /// The entry in `stored`, without the mark of the first of its start. `None` when this build knows no such entry.
    pub(super) fn of(stored: &Stored<'_>) -> Option<Self> {
        // `COLUMNS` has their names. Each holds a value of its type or is missing.
        let [
            sequence,
            _previous_hash,
            at_utc_us,
            recorded_late,
            clock_trusted,
            start,
            boot,
            boot_ns,
            source_utc_us,
            kind,
            operation,
            actor @ ..,
            subject,
            subject_kind,
            outcome,
            reason,
            body,
        ] = &stored.columns;
        let subject = Subject::as_stored(subject.text()?.into(), subject_kind.text()?.into());
        if !subject.is_known() || !stored.others.iter().all(Subject::is_known) {
            return None;
        }
        Some(Self {
            sequence: count(sequence)?,
            civil: time_of(at_utc_us.integer()?)?,
            clock_trusted: yes_or_no(clock_trusted)?,
            boot: BootId::new(boot.text()?).ok()?,
            monotonic: MonotonicTime::from_origin(Duration::from_nanos(
                boot_ns.integer()?.try_into().ok()?,
            )),
            recorded_late: yes_or_no(recorded_late)?,
            start: match start {
                Value::Missing => None,
                start => Some(count(start)?),
            },
            is_first_of_start: false,
            source: match source_utc_us {
                Value::Missing => None,
                source => Some(time_of(source.integer()?)?),
            },
            kind: kind.text().filter(|kind| is_kind(kind))?.into(),
            operation: match operation {
                Value::Missing => None,
                name => Some(name.text().filter(|name| is_dotted(name))?.into()),
            },
            actor: Actor::of_columns(actor)?,
            subject,
            others: stored.others.clone(),
            outcome: match (outcome, reason) {
                (Value::Missing, Value::Missing) => None,
                (outcome, reason) => Some(Outcome::of_columns(outcome.text()?, reason.text())?),
            },
            body: body.text()?.into(),
        })
    }
}

/// What may go into a line of the log.
impl fmt::Debug for StoredEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredEntry")
            .field("sequence", &self.sequence)
            .field("kind", &self.kind)
            .field("start", &self.start)
            .field("is_first_of_start", &self.is_first_of_start)
            .field("subject", &self.subject)
            .finish_non_exhaustive()
    }
}

/// A number from 1 on.
fn count(value: &Value<'_>) -> Option<u64> {
    let count = value.integer()?;
    (count > 0).then_some(count.unsigned_abs())
}

fn yes_or_no(value: &Value<'_>) -> Option<bool> {
    match value.integer()? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
