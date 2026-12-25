//! The lines of the log about what the node uses itself.
//!
//! There is one for each writer, one for each crate that has changed the store, one for its queue, one for the memory of
//! each part that tells it, and two for the memory of the whole process: when the node has started, once an hour, and at
//! the end of a stop, after the last writer that they are about. A budget run takes the difference of two of them. A
//! process that ends on a [core fault](super::CoreFault) has no last ones.
//!
//! What a part says is read on a thread that can be held up, with a limit, so neither the task that runs the node nor a
//! stop waits for a part that hangs.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::{Clock, utc_text};
use kelva_base::meter::{Answer, Meter, PartReading, Reading, Readings, Said, Source};
use kelva_base::store::{INTO_THE_LOG, Store};
use kelva_runtime::rule::Footprint;
use kelva_runtime::state_writer;
use tokio::time::sleep;
use tracing::{info, warn};

use super::aside::{READ, aside};
use super::health::{LOOK, Pace, Sources};

/// How long the parts have to say what they use, all together.
const ANSWER: Duration = Duration::from_secs(1);

const _: () = assert!(
    ANSWER.as_millis() < READ.as_millis(),
    "whoever waits for the parts goes before they have had their time"
);

/// The meter of a node, and which of its hours the log has.
#[derive(Debug)]
pub(super) struct Metering {
    pub(super) meter: Meter,
    pace: Pace,
    told: Option<u64>,
}

impl Metering {
    /// Adds what `store` knows to `meter`. It does not keep the store open.
    pub(super) fn of(meter: Meter, store: &Store, clock: Clock) -> Self {
        store.add_to(&meter);
        let snapshots = store.written_by(state_writer::PART);
        meter.add("snapshots", Source::part_of(INTO_THE_LOG, snapshots));
        Self {
            meter,
            pace: Pace::by(clock),
            told: None,
        }
    }

    /// Adds how much memory the parts behind `sources` take. It keeps no part running and does not keep the store open. What
    /// it keeps is the table of the points and what the driver knows, so the last lines still tell of them.
    pub(super) fn with_memory_of(self, sources: &Sources) -> Self {
        let engines = sources.engines.clone();
        let engines = move || engines.iter().map(Footprint::bytes).sum();
        self.meter.add("engines", Source::estimated(engines));
        let (latest, claims) = (sources.latest.clone(), sources.commands.footprint());
        let points = move || latest.memory().saturating_add(claims.bytes());
        self.meter.add("point_table", Source::estimated(points));
        let read = Arc::clone(&sources.read);
        self.meter
            .add("driver", Source::estimated(move || read.memory()));
        let api = sources.api.clone();
        self.meter
            .add("api", Source::estimated(move || api.bytes()));
        self
    }

    /// Looks once a second, and has the lines written at the first look and whenever another hour is over. It never comes
    /// back, and may be dropped and called again at any time.
    pub(super) async fn follow(&mut self) -> Infallible {
        loop {
            let mut left = self.pace.left();
            if left.is_zero() {
                let hour = Some(self.meter.look());
                if self.told != hour && self.tell().await {
                    self.told = hour;
                }
                left = LOOK;
            }
            sleep(left).await;
        }
    }

    /// Writes the last lines, or that there are none.
    pub(super) async fn tell_the_last(&self) {
        if !self.tell().await {
            warn!(
                "the log has no last lines about what the node uses, because nobody could read it in time"
            );
        }
    }

    /// Writes the lines as they are now. `false` when there are none, because no thread came to read the parts in time.
    async fn tell(&self) -> bool {
        let meter = self.meter.clone();
        let readings = aside(READ, move || meter.readings(ANSWER)).await;
        readings.iter().for_each(tell);
        readings.is_some()
    }
}

pub(super) fn tell(readings: &Readings) {
    let Readings {
        since,
        parts,
        memory,
    } = readings;
    // Nobody needs less than a second of it.
    let whole = since.duration_since(UNIX_EPOCH).unwrap_or_default();
    let since = utc_text(UNIX_EPOCH + Duration::from_secs(whole.as_secs()));
    for PartReading { name: part, said } in parts {
        match said {
            Said::Written {
                total,
                day,
                part_of,
            } => {
                let (total, day) = (total.to_string(), day.to_string());
                info!(part, total, day, part_of, since, "bytes written");
            }
            Said::Answered(Ok(Answer::Held(crates, found))) => {
                for times in crates {
                    let (by, changes, over_50_ms) = (times.by, times.changes, times.over_the_bound);
                    let (longest_ms, found) = (ms(times.longest), found.code());
                    info!(
                        part,
                        by, changes, longest_ms, over_50_ms, found, "how long the store was held"
                    );
                }
            }
            Said::Answered(Ok(Answer::Waited(longest, found))) => {
                let [command_ms, other_ms] = [longest.command, longest.other].map(ms);
                let found = found.code();
                info!(
                    part,
                    command_ms, other_ms, found, "the longest waits for the store"
                );
            }
            Said::Memory(bytes @ Reading::Known(..)) => {
                info!(part, bytes = bytes.to_string(), "memory used");
            }
            Said::Answered(Err(reason)) | Said::Memory(Reading::Unknown(reason)) => {
                let reason = reason.code();
                warn!(part, reason, "a part does not say what it uses");
            }
        }
    }
    info!(total = memory.total.to_string(), "memory of the process");
    let not_accounted = memory.not_accounted.to_string();
    info!(not_accounted, "memory that no part explains");
}

/// In milliseconds, with one digit behind the point.
fn ms(time: Duration) -> f64 {
    (time.as_secs_f64() * 10_000.0).round() / 10.0
}
