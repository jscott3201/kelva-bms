//! How often the node has started within the hour that ends with this start.
//!
//! A node that keeps restarting loses a frame of its fault rules each time, and commands nothing for a while. So three starts
//! within an hour raise a flag, also when a person asked for each of them: this start and the two before it. The flag is over
//! when this run is an hour old.
//!
//! # Only the boot clock measures the hour
//!
//! The time of day is not read here, whether the node trusts it or not. A clock chip can be hours behind and be trusted all the
//! same, and be put right between two runs, and then the time between the two looks hours longer than it was.
//!
//! - Two starts in one boot of the box are as far apart as the boot clock says.
//! - From a start before a reboot, only the length of its run counts: from the entry of the start to the last entry of the run.
//!   Nobody knows how long the box was off after that, so it counts as no time.
//!
//! So a start counts for at most as old as it is, never for older. The flag can come too early, for a box that is switched on
//! three times for a few minutes, however far apart the days are. It never comes too late, as long as the journal shows the
//! starts.
//!
//! # What cannot be read
//!
//! A start whose own entry is damaged counts, and adds no time. So does one whose entry is gone, or is not in the index by kinds.
//! The numbers of the starts on both sides say how many of them there are. The count rests on this: a number is
//! [given](kelva_base::store::start::raise) in one change with the entry of its start and nowhere else, so neither a start that is
//! refused nor a step of the command line uses one up. The first start has 1, so the numbers also tell what was before the
//! oldest entry. That holds until the journal can be pruned (AIO-270), which then has to give the look a lowest start number.
//!
//! The numbers begin again when somebody takes the counted starts out of the store. Between the last start before that and the
//! first one after it, only what is left of a lost start shows it: the last entry before a start is then of another run than
//! the nearest entry of a start that can be read. That shows one lost start at most.
//!
//! A run whose last entry is damaged ends with the nearest one before it that can be read, 64 numbers back at most. Without one
//! it counts as no time.
//!
//! When the store gives an error, nobody can look any further. Then nobody knows how many starts there were, unless there were
//! enough for the flag already. The log has the error.
//!
//! # When it looks
//!
//! Once, when the node reads for the first time what its parts use, on a thread of the [registry](kelva_base::meter). No step
//! of the start waits for it, so none can fail for it.

use std::fmt;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::journal::{
    NoEntry, SHAPE, SUBJECT_SHAPE, StoredEntry, last_of_a_run, last_of_kind,
};
use kelva_base::meter::{Reason, Starts};
use kelva_base::store::{ReadTables, Store, StoreError};
use tracing::warn;

use super::journal::START;

/// How long a start counts, and how long the flag stays.
const AN_HOUR: Duration = Duration::from_secs(3600);

/// So many within an hour raise the flag.
const TOO_MANY: u32 = 3;

/// It looks at no more than these.
const MOST: u32 = 100;

/// The starts of the node within an hour, for the registry. A clone is the same one.
#[derive(Clone)]
pub(super) struct RecentStarts(Arc<Shared>);

struct Shared {
    clock: Clock,
    /// When this run began.
    began: MonotonicTime,
    /// The number of this start, and that of the entry with which it began.
    start: u64,
    entry: u64,
    /// Until somebody looks. It keeps the store open.
    store: Mutex<Option<Store>>,
    counted: OnceLock<Result<Counted, Reason>>,
}

impl fmt::Debug for RecentStarts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecentStarts").finish_non_exhaustive()
    }
}

impl RecentStarts {
    /// Those before the start with the number `start`, whose first entry in the journal of `store` has the number `entry`, in a
    /// run that began at `began` by `clock`. It keeps the store open until somebody has [looked](Self::look), or until it [lets
    /// go](Self::let_go).
    pub(super) fn before(
        (start, entry): (u64, u64),
        store: Store,
        began: MonotonicTime,
        clock: Clock,
    ) -> Self {
        Self(Arc::new(Shared {
            clock,
            began,
            start,
            entry,
            store: Mutex::new(Some(store)),
            counted: OnceLock::new(),
        }))
    }

    /// Looks into the journal when nobody has done so yet, and waits for whoever does it now. That can take as long as the disk
    /// takes.
    pub(super) fn look(&self) -> Result<Starts, Reason> {
        let counted = self.0.counted.get_or_init(|| {
            // Without it the node stops, and nobody has asked before.
            let store = self.let_go().ok_or(Reason::NoAnswer)?;
            let mut counted = Counted::THIS_START;
            // The store gives nothing of what was read before an error of the disk. So the count is not in there.
            let read = store.read_tables(&[SHAPE, SUBJECT_SHAPE], |moment| {
                counted.go_back(
                    (self.0.start, self.0.entry),
                    |up_to| last_of_kind(moment, START.name(), up_to),
                    |before| last_of_a_run(moment, before),
                )
            });
            if let Err(error) = &read {
                warn!(%error, "not every start in the journal could be read");
            }
            counted.when(read.is_err()).ok_or(Reason::NotRead)
        });
        self.now(counted)
    }

    /// The same for whoever cannot wait. `None` until somebody has looked.
    pub(super) fn found(&self) -> Option<Result<Starts, Reason>> {
        self.0.counted.get().map(|counted| self.now(counted))
    }

    /// Gives the store away, so that it can close. Whoever looks for the first time after that has no answer.
    pub(super) fn let_go(&self) -> Option<Store> {
        // Nothing panics with it.
        let store = self.0.store.lock();
        store.unwrap_or_else(PoisonError::into_inner).take()
    }

    /// What was counted, with the flag as it is now.
    fn now(&self, counted: &Result<Counted, Reason>) -> Result<Starts, Reason> {
        let runs = self.0.clock.now().monotonic();
        let runs = runs.checked_duration_since(self.0.began);
        let is_young = runs.unwrap_or_default() < AN_HOUR;
        counted.map(|counted| Starts {
            within_an_hour: counted.starts,
            is_at_least: counted.is_at_least,
            across_reboots: counted.across_reboots,
            is_flagged: is_young && counted.starts >= TOO_MANY,
        })
    }
}

/// What the journal says of the starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counted {
    starts: u32,
    is_at_least: bool,
    across_reboots: u32,
}

impl Counted {
    /// It is one, whatever has become of its entry.
    const THIS_START: Self = Self {
        starts: 1,
        is_at_least: false,
        across_reboots: 0,
    };

    /// What is known when nobody looks any further, because an error `cut_short` the look or because it is over. `None` when there
    /// can be more and there are too few for the flag.
    fn when(mut self, cut_short: bool) -> Option<Self> {
        self.is_at_least = cut_short || self.starts >= MOST;
        self.starts = self.starts.min(MOST);
        (!cut_short || self.starts >= TOO_MANY).then_some(self)
    }

    fn add(&mut self, starts: u64) {
        let starts = u32::try_from(starts).unwrap_or(MOST);
        self.starts = self.starts.saturating_add(starts);
    }

    /// Adds the starts before the one with the number `number`, whose entry has the number `entry`. `start_up_to` gives the last
    /// entry of a start up to a number, and `last_of_a_run` the nearest entry of any run below one.
    ///
    /// The error says that there can be more, and nobody can look. What was counted before it stays.
    fn go_back(
        &mut self,
        (number, entry): (u64, u64),
        start_up_to: impl Fn(u64) -> Result<Option<StoredEntry>, NoEntry>,
        last_of_a_run: impl Fn(u64) -> Result<Option<StoredEntry>, StoreError>,
    ) -> Result<(), NoEntry> {
        let mut later = match start_up_to(entry) {
            Err(NoEntry::Damaged(_)) => None,
            found => found?.filter(|found| found.sequence == entry),
        };
        // How old the last start is whose entry could be read. It can be older, and never younger.
        let mut age = Duration::ZERO;
        let mut before = entry;
        // The number of that start, and how many were counted since then.
        let (mut number, mut damaged) = (Some(number), 0);
        while self.starts < MOST {
            let start = match start_up_to(before.saturating_sub(1)) {
                Err(NoEntry::Damaged(broken)) => {
                    before = below(before, broken.sequence.try_into().unwrap_or(0))?;
                    self.add(1);
                    damaged += 1;
                    continue;
                }
                found => found?,
            };
            // Nothing else may be left of those that are missing.
            let found = start.as_ref().map_or(Some(0), |start| start.start);
            let between = number.zip(found).map_or(0, |(later, found)| {
                later.saturating_sub(found).saturating_sub(1)
            });
            self.add(between.saturating_sub(damaged));
            let last = last_of_a_run(before)?;
            let run = start.as_ref().map(|start| (start.start, &start.boot));
            let is_its_own = |last: &StoredEntry| run == Some((last.start, &last.boot));
            // The entry of the start of that run is not there, and the numbers do not say so.
            let is_of_another = last.as_ref().is_some_and(|last| !is_its_own(last));
            self.add(u64::from(is_of_another && between <= damaged));
            let last = last.filter(is_its_own);
            let Some(start) = start.filter(|_| self.starts < MOST) else {
                return Ok(());
            };
            let is_after_a_reboot = later.as_ref().is_some_and(|it| it.boot != start.boot);
            // Within one boot the clock says how long it was to the later start, and else how long the run was.
            let until = later.filter(|later| later.boot == start.boot).or(last);
            let passed = until.and_then(|it| it.monotonic.checked_duration_since(start.monotonic));
            age = age.saturating_add(passed.unwrap_or_default());
            if age > AN_HOUR {
                return Ok(());
            }
            self.add(1);
            self.across_reboots += u32::from(is_after_a_reboot);
            before = start.sequence;
            (number, damaged) = (start.start, 0);
            later = Some(start);
        }
        Ok(())
    }
}

/// The number of the damaged entry to go on from. So the look only goes back, whatever a damaged index says.
fn below(before: u64, sequence: u64) -> Result<u64, StoreError> {
    if (1..before).contains(&sequence) {
        return Ok(sequence);
    }
    let error = format!("the journal gives the entry {sequence} for one before {before}");
    Err(StoreError::Sqlite(error))
}

#[cfg(test)]
mod tests;
