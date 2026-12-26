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
//! A start whose own entry is damaged counts, and adds no time. So does one whose entry is gone, when the journal shows it: the
//! last entry before a start is then of another run than the nearest entry of a start that can be read. It shows no more than
//! one between two of those, and none that has left no other entry.
//!
//! A run whose last entry is damaged ends with the nearest one before it that can be read, 64 numbers back at most. Without one
//! it counts as no time.
//!
//! When the store gives an error, nobody can look any further. Then nobody knows how many starts there were, unless there were
//! enough for the flag already.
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
    /// The number of the entry with which this start began.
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
    /// Those before the start whose first entry in the journal of `store` has the number `entry`, in a run that began at `began`
    /// by `clock`. It keeps the store open until somebody has [looked](Self::look), or until it [lets go](Self::let_go).
    pub(super) fn before(entry: u64, store: Store, began: MonotonicTime, clock: Clock) -> Self {
        Self(Arc::new(Shared {
            clock,
            began,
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
            let entry = self.0.entry;
            let counted = store.read_tables(&[SHAPE, SUBJECT_SHAPE], |moment| {
                Ok::<_, StoreError>(Counted::up_to(
                    entry,
                    |up_to| last_of_kind(moment, START.name(), up_to),
                    |before| last_of_a_run(moment, before),
                ))
            });
            counted.unwrap_or(None).ok_or(Reason::NotRead)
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
    /// Goes back from the start whose entry has the number `entry`. `start_up_to` gives the last entry of a start up to a number,
    /// and `last_of_a_run` the nearest entry of any run below one. `None` when the store gives an error before there are enough
    /// for the flag.
    fn up_to(
        entry: u64,
        start_up_to: impl Fn(u64) -> Result<Option<StoredEntry>, NoEntry>,
        last_of_a_run: impl Fn(u64) -> Result<Option<StoredEntry>, StoreError>,
    ) -> Option<Self> {
        // This start is one, whatever has become of its entry.
        let mut counted = Self {
            starts: 1,
            is_at_least: false,
            across_reboots: 0,
        };
        let ended = counted.go_back(entry, start_up_to, last_of_a_run);
        counted.is_at_least = ended.is_err() || counted.starts >= MOST;
        counted.starts = counted.starts.min(MOST);
        (ended.is_ok() || counted.starts >= TOO_MANY).then_some(counted)
    }

    /// The error says that there can be more, and nobody can look.
    fn go_back(
        &mut self,
        entry: u64,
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
        while self.starts < MOST {
            let start = match start_up_to(before - 1) {
                Err(NoEntry::Damaged(broken)) => {
                    self.starts += 1;
                    before = broken.sequence.unsigned_abs();
                    continue;
                }
                found => found?,
            };
            let last = last_of_a_run(before)?;
            let run = start.as_ref().map(|start| (start.start, &start.boot));
            let is_its_own = |last: &StoredEntry| run == Some((last.start, &last.boot));
            // The entry of the start of that run is not there.
            self.starts += u32::from(last.as_ref().is_some_and(|last| !is_its_own(last)));
            let last = last.filter(is_its_own);
            let Some(start) = start else {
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
            self.starts += 1;
            self.across_reboots += u32::from(is_after_a_reboot);
            before = start.sequence;
            later = Some(start);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
