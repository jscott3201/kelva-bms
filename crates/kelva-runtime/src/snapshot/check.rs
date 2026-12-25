//! The checks that a stored snapshot has to pass before anything goes on from it.

use std::error::Error;
use std::fmt;
use std::time::Duration;

use kelva_base::clock::BootId;
use kelva_base::id::EquipmentId;
use kelva_base::store::{MOST_BYTES, StoreError};
use rusqlite::types::Value as Sql;
use rusqlite::{OptionalExtension, Transaction};

use super::{InstanceName, LONGEST_SILENCE, LastFrame, NUMBER, SNAPSHOTS, ThisStart, VALUES};
use crate::binding::BoundRule;
use crate::gap::MarkRow;
use crate::journal::SnapshotsRefused;
use crate::row::{integer, text_in};
use crate::rule::engine_version;

/// Where the row of an instance is. What names it beside that is compared, and not looked for.
const WHICH: &str = "WHERE rule = ? AND equipment = ?";

/// The bytes of the texts and the blobs of a row. SQLite knows them without reading the values.
const LENGTH: &str = "\
SELECT octet_length(rule) + octet_length(equipment) + octet_length(program_key) + octet_length(bound)
    + octet_length(engine_version) + octet_length(node_build) + octet_length(boot) + octet_length(state)
    + octet_length(digest)
FROM runtime_snapshot";

/// How many numbers a row has beside them.
const NUMBERS: usize = 7;

/// The most bytes of a version of the engine.
const LONGEST_VERSION: usize = 64;

/// A snapshot that has passed every check but that of the gap, which is for its [last frame](Self::last_frame).
///
/// Only [`look_up`] makes one, and whatever goes on from it takes it. But a start that looks again gets another one of the
/// same snapshot. That only the first engine of an instance in a start goes on from one is up to the
/// [instance](crate::instance), which passes it on with its first order.
#[derive(Debug)]
pub struct Checked {
    last_frame: LastFrame,
    frame_number: u64,
    engine_time: Duration,
    /// The engine's bytes. Nothing has looked into them.
    pub(crate) state: Vec<u8>,
}

impl Checked {
    /// When the last accepted frame was, and how long the inputs may be silent from then on.
    #[must_use]
    pub const fn last_frame(&self) -> &LastFrame {
        &self.last_frame
    }

    /// The number of that frame in its run.
    #[must_use]
    pub const fn frame_number(&self) -> u64 {
        self.frame_number
    }

    /// The time that the program was told in that frame. The next one is a period later for it, however long the node was
    /// away.
    #[must_use]
    pub const fn engine_time(&self) -> Duration {
        self.engine_time
    }
}

/// Why an instance does not go on from a snapshot. It starts fresh then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// There is none of this instance.
    NoSnapshot,
    /// The store does not give it, such as from a page that is malformed.
    Unreadable(StoreError),
    /// It has this many bytes, which is more than a node writes. They were not read.
    TooLong(usize),
    /// It is not as it was stored: somebody has altered it, or the disk has.
    Altered,
    /// It is not from the start right before this one, but from the one with this number.
    NotTheLastStop(i64),
    /// Another version of the engine wrote it, this one.
    OtherEngineVersion(String),
    /// The rule runs on something else now or with another program, or nobody has said what its points are bound to.
    OtherInstance,
    /// The engine does not take the state, for this reason.
    RefusedByEngine(String),
    /// The instance failed in this way before a frame after it was accepted. It has the code of a refusal by the engine.
    FailedAfterIt(String),
}

impl Refusal {
    /// Its one spelling, for the entries of the journal, which stay for good. A snapshot that nobody can read is damaged,
    /// however that shows.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NoSnapshot => "no_snapshot",
            Self::Unreadable(_) | Self::TooLong(_) | Self::Altered => "damaged",
            Self::NotTheLastStop(_) => "not_the_last_stop",
            Self::OtherEngineVersion(_) => "other_engine_version",
            Self::OtherInstance => "other_instance",
            Self::RefusedByEngine(_) | Self::FailedAfterIt(_) => "refused_by_engine",
        }
    }
}

impl From<StoreError> for Refusal {
    fn from(why: StoreError) -> Self {
        Self::Unreadable(why)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSnapshot => f.write_str("there is no snapshot of the instance"),
            Self::Unreadable(why) => write!(f, "the snapshot cannot be read: {why}"),
            Self::TooLong(bytes) => write!(f, "the snapshot is too long: {bytes} bytes"),
            Self::Altered => f.write_str("the snapshot is not as it was stored"),
            Self::NotTheLastStop(it) => write!(f, "the snapshot is from another start, {it}"),
            Self::OtherEngineVersion(it) => write!(f, "the snapshot is from the engine {it}"),
            Self::OtherInstance => f.write_str("the snapshot is of another program or binding"),
            Self::RefusedByEngine(why) => write!(f, "the engine refuses the snapshot: {why}"),
            Self::FailedAfterIt(why) => {
                write!(f, "no frame after the snapshot was accepted: {why}")
            }
        }
    }
}

impl Error for Refusal {}

/// What a start of the node has found of an instance, for [that instance](crate::instance::Instance::start_from) to begin
/// with.
#[derive(Debug)]
pub struct Found {
    pub(crate) snapshot: Result<Checked, Refusal>,
    /// The run of the boot clock that the start is in.
    pub(crate) boot: BootId,
}

impl Found {
    /// [Looks up](look_up) the snapshot of the instance of `rule` on `equipment`, for `this` start. It reads nothing when the
    /// [class](crate::rule::RestartClass) of the rule always starts fresh.
    #[must_use]
    pub fn look_for(
        moment: &Transaction<'_>,
        rule: &BoundRule,
        equipment: EquipmentId,
        this: &ThisStart,
    ) -> Self {
        let snapshot = if rule.restart_class.may_go_on() {
            look_up(moment, &InstanceName::of(rule, equipment), this)
        } else {
            Err(Refusal::NoSnapshot)
        };
        Self {
            snapshot,
            boot: this.boot.clone(),
        }
    }

    /// Why the store did not give the snapshot, when that is why there is none. The instance starts fresh then.
    #[must_use]
    pub const fn store_error(&self) -> Option<&StoreError> {
        match &self.snapshot {
            Err(Refusal::Unreadable(why)) => Some(why),
            _ => None,
        }
    }

    /// The same when nobody could look, for this reason. The instance starts fresh.
    #[must_use]
    pub fn unreadable(why: StoreError, this: &ThisStart) -> Self {
        Self {
            snapshot: Err(why.into()),
            boot: this.boot.clone(),
        }
    }
}

/// Looks for the snapshot of the instance `name`, for `this` start of the node. It goes through the
/// [checks](super#the-order-of-the-checks), and what comes out is still to be held against the gap.
///
/// # Errors
///
/// The [`Refusal`] of the first check that fails.
pub fn look_up(
    moment: &Transaction<'_>,
    name: &InstanceName,
    this: &ThisStart,
) -> Result<Checked, Refusal> {
    let why = |error| SNAPSHOTS.shape.why(moment, error);
    let [rule, equipment, ..] = name.columns();
    let length = format!("{LENGTH} {WHICH}");
    let length = moment.query_row(&length, [&rule, &equipment], |row| row.get::<_, i64>(0));
    let length = length.optional().map_err(why)?;
    let length = length.ok_or(Refusal::NoSnapshot)?;
    let bytes = usize::try_from(length).unwrap_or(usize::MAX);
    let bytes = bytes.saturating_add(NUMBERS * NUMBER);
    if bytes > MOST_BYTES {
        return Err(Refusal::TooLong(bytes));
    }
    let mut rows = SNAPSHOTS.rows(moment, WHICH, [&rule, &equipment], 1)?;
    judge(rows.pop().ok_or(Refusal::NoSnapshot)?, name, this)
}

/// What the start right before `this` one stored with another version of the engine. No instance can go on from any of it.
/// `None` when there is nothing of the kind.
///
/// One that is damaged is no snapshot of any version, so this reads each of them whole, one after the other. There are none
/// but in the first start after the engine was changed. They all have one version then, and when somebody has altered the
/// store so that they have several, this names one of them.
///
/// # Errors
///
/// When the store does not give them.
pub fn refused_by_version(
    moment: &Transaction<'_>,
    this: &ThisStart,
) -> Result<Option<SnapshotsRefused>, StoreError> {
    // Its length comes first, and is read without the text. So no text that somebody has put there is read to compare it.
    let which = format!(
        "WHERE start = ? AND octet_length(engine_version) <= {LONGEST_VERSION} AND engine_version <> ?"
    );
    let mut refused = None;
    let written = (the_one_before(this), engine_version());
    SNAPSHOTS.each(moment, &which, written, |row| {
        let written = SNAPSHOTS.opened(row);
        let written = written.and_then(|(values, _)| Written::of(values));
        if let Some(Written { engine_version, .. }) = written {
            let none = SnapshotsRefused {
                engine_version,
                snapshots: 0,
            };
            refused.get_or_insert(none).snapshots += 1;
        }
        Ok::<_, StoreError>(())
    })?;
    Ok(refused)
}

/// The number of the start right before `this` one. `None` for a number that no store can count to.
fn the_one_before(this: &ThisStart) -> Option<i64> {
    let this = i64::try_from(this.number).ok()?;
    Some(this.saturating_sub(1))
}

/// Goes through the checks of a row that was read, in their order.
pub(super) fn judge(
    row: Vec<Sql>,
    name: &InstanceName,
    this: &ThisStart,
) -> Result<Checked, Refusal> {
    let (values, _) = SNAPSHOTS.opened::<VALUES>(row).ok_or(Refusal::Altered)?;
    let written = Written::of(values).ok_or(Refusal::Altered)?;
    // Any earlier start is too old, and not only a later one wrong.
    if the_one_before(this) != Some(written.start) {
        return Err(Refusal::NotTheLastStop(written.start));
    }
    if written.engine_version != engine_version() {
        return Err(Refusal::OtherEngineVersion(written.engine_version));
    }
    if !name.is_in(&written.name) {
        return Err(Refusal::OtherInstance);
    }
    Ok(written.snapshot)
}

/// What a row says.
struct Written {
    name: [Sql; 4],
    start: i64,
    engine_version: String,
    snapshot: Checked,
}

impl Written {
    /// `None` when a value is none that a node writes there. Somebody has worked out the digest again then.
    fn of(values: [Sql; VALUES]) -> Option<Self> {
        let [
            rule,
            equipment,
            program_key,
            bound,
            start,
            engine_version,
            _node_build,
            frame_number,
            engine_time,
            boot,
            boot_ns,
            at_utc_us,
            clock_trusted,
            silence_left,
            state,
        ] = values;
        let mark = MarkRow {
            boot: text_in(&boot)?.to_owned(),
            boot_ns: integer(&boot_ns)?,
            at_utc_us: integer(&at_utc_us)?,
            clock_trusted: integer(&clock_trusted)?,
        };
        let not_negative = |value| u64::try_from(integer(value)?).ok();
        let silence_left = match &silence_left {
            Sql::Null => None,
            left => {
                let left = Duration::from_nanos(not_negative(left)?);
                Some((left <= LONGEST_SILENCE).then_some(left)?)
            }
        };
        let Sql::Blob(state) = state else {
            return None;
        };
        Some(Self {
            name: [rule, equipment, program_key, bound],
            start: integer(&start)?,
            engine_version: { text_in(&engine_version) }
                .filter(|it| is_version(it))?
                .to_owned(),
            snapshot: Checked {
                last_frame: LastFrame {
                    mark: mark.try_into().ok()?,
                    silence_left,
                },
                frame_number: not_negative(&frame_number)?,
                engine_time: Duration::from_nanos(not_negative(&engine_time)?),
                state,
            },
        })
    }
}

/// Whether an engine can have this version. It may have a suffix, and nothing that a log or an entry of the journal could
/// not take.
fn is_version(text: &str) -> bool {
    let is_fine = |byte: u8| byte.is_ascii_alphanumeric() || b".-+".contains(&byte);
    (1..=LONGEST_VERSION).contains(&text.len()) && text.bytes().all(is_fine)
}
