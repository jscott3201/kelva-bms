//! The state of a fault rule from its last frame, for the next start of the node.
//!
//! A rule that starts fresh waits for its delays to run again. When the node was stopped in order and is back before a
//! reading was missed, there is no need for that: the engine can go on from the state that it had. So each instance is
//! [captured](crate::instance::Instance::capture) once, after its last frame, and that is a [`Snapshot`]. The next start
//! [looks it up](look_up), and gets a [`Checked`] or a [`Refusal`]. Only a checked one goes into an engine.
//!
//! Whether the rule may go on is [decided elsewhere](crate::restart). That hangs on the [gap](crate::gap), which is the last
//! check, and on the kind of the rule. An instance can be [started](crate::instance::Instance::start_from) with what was
//! [found](Found) of it. The node starts none like that yet: it stores the snapshots, and says how many
//! [another version](refused_by_version) of the engine wrote.
//!
//! # Good for the next start only
//!
//! A snapshot has the number of the start that wrote it, and a start takes only those of the one right before it. So no
//! later start uses the same state again: after a crash soon after a restore the snapshot is two starts old, and nothing had
//! to be written before the restored engine ran. A copy of the store that somebody puts back brings its counter and its rows
//! with it. Those pass here once more, and only the gap refuses them.
//!
//! Within one start nothing here counts. [`look_up`] gives the same snapshot as often as it is asked. The
//! [instance](crate::instance) sees to it that only its first engine in a start is a restored one: after a hold or a panic
//! the rule starts fresh.
//!
//! # The order of the checks
//!
//! The first one that fails counts: whether there is a row, how long it is, its digest, the start that wrote it, the
//! version of the engine, and the [name](InstanceName) of the instance. The engine's bytes are decoded after all of them,
//! in the [restore](crate::rule). The length is asked of the store, so a row that no node can have written is never read.
//!
//! The digest has no key. It is there against damage and mix-ups, not against somebody who may write to the store. What such
//! a row says can get into the log and the journal, so a version of the engine that could be none is damage too.
//!
//! # The table
//!
//! `runtime_snapshot` has one row for each instance (record kind: runtime). A row is written as a whole with its digest, in
//! [one statement](Snapshot::into_statement) that replaces the one of the same instance. Nothing here runs it. The
//! [state writer](crate::state_writer) does. It puts as many into a change as [fit](Snapshot::bytes), and deletes what an
//! earlier start has left.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md` (AIO-7), "State snapshot and restart".

mod check;
mod name;

use std::time::Duration;

use kelva_base::clock::BootId;
use kelva_base::store::{MOST_BYTES, Shape, Statement};
use rusqlite::types::Value as Sql;

use crate::gap::{Mark, MarkRow};
use crate::row::Table;
use crate::rule::engine_version;

pub use check::{Checked, Found, Refusal, look_up, refused_by_version};
pub use name::InstanceName;

/// How many values a row has in front of its digest.
const VALUES: usize = 15;

/// The bytes that a number and a digest count for in a change.
const NUMBER: usize = size_of::<i64>();
const DIGEST: usize = 32;

/// The snapshots. The name of the instance comes first, and the start before everything that can be long, so that the rows
/// of an earlier start are found without the engine's bytes.
const SNAPSHOTS: Table = Table {
    shape: SHAPE,
    columns: &[
        "rule",
        "equipment",
        "program_key",
        "bound",
        "start",
        "engine_version",
        "node_build",
        "frame_number",
        "engine_time_ns",
        "boot",
        "boot_ns",
        "at_utc_us",
        "clock_trusted",
        "silence_left_ns",
        "state",
        "digest",
    ],
    longest: MOST_BYTES,
};

/// The table of the snapshots.
pub const SHAPE: Shape = Shape {
    name: "runtime_snapshot",
    table: "\
CREATE TABLE runtime_snapshot (
    rule TEXT NOT NULL,
    equipment TEXT NOT NULL,
    program_key BLOB NOT NULL CHECK (length(program_key) = 32),
    bound BLOB NOT NULL CHECK (length(bound) = 32),
    start INTEGER NOT NULL CHECK (start > 0),
    engine_version TEXT NOT NULL,
    node_build TEXT NOT NULL,
    frame_number INTEGER NOT NULL CHECK (frame_number >= 0),
    engine_time_ns INTEGER NOT NULL CHECK (engine_time_ns >= 0),
    boot TEXT NOT NULL,
    boot_ns INTEGER NOT NULL CHECK (boot_ns >= 0),
    at_utc_us INTEGER NOT NULL,
    clock_trusted INTEGER NOT NULL CHECK (clock_trusted IN (0, 1)),
    silence_left_ns INTEGER CHECK (silence_left_ns >= 0),
    state BLOB NOT NULL,
    digest BLOB NOT NULL CHECK (length(digest) = 32)
) STRICT",
    indexes: &[(
        "runtime_snapshot_by_instance",
        "CREATE UNIQUE INDEX runtime_snapshot_by_instance ON runtime_snapshot (rule, equipment)",
    )],
};

/// Stores a row, in the place of the one of the same instance.
const STORE: &str = "\
INSERT OR REPLACE INTO runtime_snapshot (
    rule, equipment, program_key, bound, start, engine_version, node_build, frame_number, engine_time_ns,
    boot, boot_ns, at_utc_us, clock_trusted, silence_left_ns, state, digest
) VALUES (
    :rule, :equipment, :program_key, :bound, :start, :engine_version, :node_build, :frame_number, :engine_time_ns,
    :boot, :boot_ns, :at_utc_us, :clock_trusted, :silence_left_ns, :state, :digest
)";

/// The parameters of [`STORE`], in the order of the columns.
const PARAMETERS: [&str; VALUES + 1] = [
    ":rule",
    ":equipment",
    ":program_key",
    ":bound",
    ":start",
    ":engine_version",
    ":node_build",
    ":frame_number",
    ":engine_time_ns",
    ":boot",
    ":boot_ns",
    ":at_utc_us",
    ":clock_trusted",
    ":silence_left_ns",
    ":state",
    ":digest",
];

/// Deletes some of the rows that other starts have written. So one change neither holds the store for long nor is ended for
/// that: the longest state in the library has half a megabyte.
const DELETE_SOME: &str = "\
DELETE FROM runtime_snapshot WHERE rowid IN (
    SELECT rowid FROM runtime_snapshot WHERE start <> :start LIMIT 64
)";

/// The start of the node that captures, or that looks for what the one before it has captured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThisStart {
    /// Its number, from the [start counter](kelva_base::store::start).
    pub number: u64,
    /// The run of the boot clock that it is in.
    pub boot: BootId,
    /// The build of the node. It is for whoever reads the table, and refuses nothing.
    pub build: String,
}

/// The longest silence that a snapshot has left for the inputs. It is the longest age limit that a node file can give a
/// point, the end of `STALE_AFTER` in `kelva-node`. What is left of a longer one is stored as this, which changes nothing:
/// the longest gap that a rule goes on after is 375 s.
const LONGEST_SILENCE: Duration = Duration::from_secs(15 * 60);

/// What a start [holds against its clocks](crate::restart) before a rule goes on from the state after its last frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastFrame {
    /// When the frame was.
    pub mark: Mark,
    /// How long the inputs of the rule may be silent from then on. While a rule runs, an input that may be silent for longer
    /// than a period has a [check of its own](crate::continuity), and two readings further apart than its age limit start
    /// the rule fresh. This carries that check over the stop: it is the age limit of the input less the age that the
    /// frame's reading of it had, and the least of these for several inputs. `None` when no input has such a check, which
    /// is not the same as nothing left.
    pub silence_left: Option<Duration>,
}

/// The state of one instance after its last frame, and what a start has to know of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot([Sql; VALUES]);

impl Snapshot {
    /// The snapshot that `start` writes of the instance `name`. `state` is the engine's after the frame `number` of its run,
    /// which was told `engine_time`, and `last` says when that frame was. More than the [longest silence](LONGEST_SILENCE)
    /// is stored as that.
    pub(crate) fn of(
        name: &InstanceName,
        start: &ThisStart,
        (number, engine_time): (u64, Duration),
        last: &LastFrame,
        state: Vec<u8>,
    ) -> Self {
        let [rule, equipment, program_key, bound] = name.columns();
        let MarkRow {
            boot,
            boot_ns,
            at_utc_us,
            clock_trusted,
        } = (&last.mark).into();
        let silence_left = last.silence_left.map(|left| left.min(LONGEST_SILENCE));
        Self([
            rule,
            equipment,
            program_key,
            bound,
            number_of(start.number.into()),
            engine_version().into(),
            start.build.clone().into(),
            number_of(number.into()),
            number_of(engine_time.as_nanos()),
            boot.into(),
            boot_ns.into(),
            at_utc_us.into(),
            clock_trusted.into(),
            silence_left.map_or(Sql::Null, |left| number_of(left.as_nanos())),
            state.into(),
        ])
    }

    /// How much of the [most bytes of a change](MOST_BYTES) it takes, with its digest. One that takes more than all of them
    /// cannot be stored.
    #[must_use]
    pub fn bytes(&self) -> usize {
        let bytes = |value: &Sql| match value {
            Sql::Null | Sql::Integer(_) | Sql::Real(_) => NUMBER,
            Sql::Text(text) => text.len(),
            Sql::Blob(bytes) => bytes.len(),
        };
        self.0.iter().map(bytes).sum::<usize>() + DIGEST
    }

    /// What stores it, in the place of the snapshot that the instance had before. It works out the digest of all of it, so
    /// it is not for a thread that has frames to run.
    #[must_use]
    pub fn into_statement(self) -> Statement {
        let sealed = SNAPSHOTS.sealed(self.0);
        Statement::new(STORE, PARAMETERS.into_iter().zip(sealed).collect())
    }

    /// The same checks as for one from the store, without a store.
    #[cfg(test)]
    pub(crate) fn passes(self, name: &InstanceName, this: &ThisStart) -> Result<Checked, Refusal> {
        check::judge(SNAPSHOTS.sealed(self.0).collect(), name, this)
    }
}

/// What deletes some of the rows that other starts than `start` have written. It changes nothing when there are none.
pub(crate) fn delete_some(start: &ThisStart) -> Statement {
    let values = vec![(":start", number_of(start.number.into()))];
    Statement::new(DELETE_SOME, values)
}

/// A number as a column holds it. None of a snapshot gets as high as that: the engine time alone would need 292 years.
fn number_of(it: u128) -> Sql {
    Sql::Integer(i64::try_from(it).unwrap_or(i64::MAX))
}

#[cfg(test)]
pub(crate) mod tests;
