//! The lines of the log about what the node uses itself.
//!
//! There is one for each writer, one for each crate that has changed the store, one for its queue, one for the memory of
//! each part that tells it, two for the memory of the whole process, one for [the starts within an hour](super::starts), one
//! for [the wear of the flash](super::flash), and one for each scan thread, of how late its frames have started. They come when
//! the node has started, once an hour, and at the end of a stop, after the last writer that they are about. A budget run takes
//! the difference of two of them. A process that ends on a [core fault](super::CoreFault) has no last ones.
//!
//! The line of the starts is a warning while they are too many. When they are counted too late for the others, their line comes
//! as soon as they are there. That of the flash is a warning from when it is nearly worn out until the node ends.
//!
//! What a part says is read on a thread that can be held up, with a limit, so neither the task that runs the node nor a
//! stop waits for a part that hangs.

use std::convert::Infallible;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::{Clock, utc_text};
use kelva_base::meter::{
    Answer, Flash, LateStarts, Meter, PartReading, Reading, Readings, Reason, Said, Source, Starts,
};
use kelva_base::store::{INTO_THE_LOG, Store};
use kelva_runtime::rule::Footprint;
use kelva_runtime::scan::ThreadMeter;
use kelva_runtime::state_writer;
use tokio::time::sleep;
use tracing::{info, warn};

use super::aside::{READ, aside};
use super::flash::FlashWear;
use super::health::{LOOK, Pace, Sources};
use super::starts::RecentStarts;

/// How long the parts have to say what they use, all together.
const ANSWER: Duration = Duration::from_secs(1);

const _: () = assert!(
    ANSWER.as_millis() < READ.as_millis(),
    "whoever waits for the parts goes before they have had their time"
);

/// The name of the starts within an hour among the parts.
const STARTS: &str = "starts";

/// The meter of a node, and which of its hours the log has.
#[derive(Debug)]
pub(super) struct Metering {
    pub(super) meter: Meter,
    pace: Pace,
    told: Option<u64>,
    starts: Option<RecentStarts>,
    /// Whether the last lines were there before the starts were counted.
    owes_the_starts: bool,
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
            starts: None,
            owes_the_starts: false,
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

    /// Adds how often the node has started within the hour before the start of `sources`. That keeps the store open until somebody
    /// has read it for the first time, or until it [lets go](Self::let_go_of_the_store).
    pub(super) fn with_starts_of(mut self, sources: &Sources, clock: Clock) -> Self {
        let (store, began) = (sources.store.clone(), self.meter.began());
        let start = (sources.start, sources.began);
        let starts = RecentStarts::before(start, store, began, clock);
        let look = starts.clone();
        self.meter
            .add(STARTS, Source::asked(move || Answer::Starts(look.look())));
        self.starts = Some(starts);
        self
    }

    /// Adds how late the frames of each scan thread have started. It copies what the threads count, so none of them waits for it,
    /// and it leaves what they tell of their lost frames to the supervisor.
    pub(super) fn with_late_frames_of(self, sources: &Sources) -> Self {
        let threads = sources.scan_threads.clone();
        let late = move || {
            let late = threads.iter().map(|(name, meter)| late_starts(name, meter));
            Answer::LateStarts(late.collect())
        };
        self.meter.add("late_frames", Source::asked(late));
        self
    }

    /// Adds how worn the flash is.
    pub(super) fn with(self, flash: Arc<FlashWear>) -> Self {
        let look = move || Answer::Flash(flash.look());
        self.meter.add("flash", Source::asked(look));
        self
    }

    /// Before the store is to close. When nobody has read the starts by now, nobody will.
    pub(super) fn let_go_of_the_store(&self) {
        drop(self.starts.as_ref().and_then(RecentStarts::let_go));
    }

    /// Looks once a second, and has the lines written at the first look and whenever another hour is over. It never comes
    /// back, and may be dropped and called again at any time.
    pub(super) async fn follow(&mut self) -> Infallible {
        loop {
            let mut left = self.pace.left();
            if left.is_zero() {
                let hour = Some(self.meter.look());
                if self.told == hour {
                    self.tell_what_it_owes();
                } else if let Some(readings) = self.read().await {
                    tell(&readings);
                    self.told = hour;
                    let is_owed = |part: &PartReading| {
                        part.name == STARTS && part.said == Said::Answered(Err(Reason::NoAnswer))
                    };
                    self.owes_the_starts = readings.parts.iter().any(is_owed);
                }
                left = LOOK;
            }
            sleep(left).await;
        }
    }

    /// Writes the line of the starts when they were counted since the others were written.
    fn tell_what_it_owes(&mut self) {
        let starts = self.starts.as_ref().filter(|_| self.owes_the_starts);
        if let Some(starts) = starts.and_then(RecentStarts::found) {
            tell_starts(STARTS, starts);
            self.owes_the_starts = false;
        }
    }

    /// Writes the last lines, or that there are none.
    pub(super) async fn tell_the_last(&self) {
        match self.read().await {
            Some(readings) => tell(&readings),
            None => warn!(
                "the log has no last lines about what the node uses, because nobody could read it in time"
            ),
        }
    }

    /// What there is to tell now. `None` when no thread came to read the parts in time.
    async fn read(&self) -> Option<Readings> {
        let meter = self.meter.clone();
        aside(READ, move || meter.readings(ANSWER)).await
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
            Said::Answered(Ok(Answer::Starts(starts))) => tell_starts(part, *starts),
            Said::Answered(Ok(Answer::Flash(flash))) => tell_flash(part, flash),
            Said::Answered(Ok(Answer::LateStarts(threads))) => {
                for late in threads {
                    let (thread, frames) = (&late.thread, late.to_string());
                    info!(part, thread, frames, "how late the frames started");
                }
            }
            Said::Memory(bytes @ Reading::Known(..)) => {
                info!(part, bytes = bytes.to_string(), "memory used");
            }
            Said::Answered(Err(reason)) | Said::Memory(Reading::Unknown(reason)) => {
                tell_unknown(part, *reason);
            }
        }
    }
    info!(total = memory.total.to_string(), "memory of the process");
    let not_accounted = memory.not_accounted.to_string();
    info!(not_accounted, "memory that no part explains");
}

fn tell_unknown(part: &str, reason: Reason) {
    let reason = reason.code();
    warn!(part, reason, "a part does not say what it uses");
}

fn tell_starts(part: &str, starts: Result<Starts, Reason>) {
    match starts {
        Ok(Starts {
            within_an_hour,
            is_at_least: at_least,
            across_reboots,
            is_flagged,
        }) => {
            if is_flagged {
                warn!(
                    part,
                    within_an_hour, at_least, across_reboots, "too many starts within an hour"
                );
            } else {
                info!(
                    part,
                    within_an_hour, at_least, across_reboots, "starts within an hour"
                );
            }
        }
        Err(reason) => tell_unknown(part, reason),
    }
}

/// The line is a warning while the flag is up, and when something could not be read that this device has. A device that has no
/// figures is no reason for one.
fn tell_flash(part: &str, flash: &Flash) {
    let device = flash.device.as_deref();
    let is_flagged = flash.is_flagged;
    let known = "how worn the flash was when the box started";
    let end = "the flash was nearly worn out when the box started";
    match &flash.wear {
        Ok(wear) => {
            let hours_ago = wear.since_boot.as_secs() / 3600;
            let [life_a, life_b] = [wear.life_a, wear.life_b].map(figure);
            let pre_end_of_life = figure(wear.pre_end_of_life);
            let unread = [
                wear.life_a.err(),
                wear.life_b.err(),
                wear.pre_end_of_life.err(),
            ];
            if is_flagged {
                warn!(
                    part,
                    device, hours_ago, life_a, life_b, pre_end_of_life, "{end}"
                );
            } else if unread.contains(&Some(Reason::NotRead)) {
                warn!(
                    part,
                    device, hours_ago, life_a, life_b, pre_end_of_life, "{known}"
                );
            } else {
                info!(
                    part,
                    device, hours_ago, life_a, life_b, pre_end_of_life, "{known}"
                );
            }
        }
        Err(reason) => {
            let unknown = "nobody can say how worn the flash is";
            let (is_unread, reason) = (*reason == Reason::NotRead, reason.code());
            if is_flagged {
                warn!(part, device, reason, "{end}");
            } else if is_unread {
                warn!(part, device, reason, "{unknown}");
            } else {
                info!(part, device, reason, "{unknown}");
            }
        }
    }
}

pub(super) fn figure(figure: Result<impl fmt::Display, Reason>) -> String {
    match figure {
        Ok(figure) => figure.to_string(),
        Err(reason) => format!("unknown {}", reason.code()),
    }
}

fn late_starts(thread: &str, meter: &ThreadMeter) -> LateStarts {
    let [within @ .., later] = meter.starts();
    LateStarts {
        thread: thread.to_owned(),
        within: ThreadMeter::BOUNDS.into_iter().zip(within).collect(),
        later,
    }
}

/// In milliseconds, with one digit behind the point.
fn ms(time: Duration) -> f64 {
    (time.as_secs_f64() * 10_000.0).round() / 10.0
}
