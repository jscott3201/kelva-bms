//! What the node uses itself: the bytes that it writes, and what its parts say when they are asked.
//!
//! [`Meter`] is the one registry of it. A part [adds itself](Meter::add) with a name and with how it is read, and nothing
//! here names a part. So the log, the health of the node and a budget run read the same numbers, and a part that does not
//! exist is absent.
//!
//! No number goes without how it was [found](Found), and what cannot be told is [unknown](Reading::Unknown) with a
//! reason, never zero.
//!
//! # Two ways to be read
//!
//! - A writer adds what it writes to a number of its own, [`Written`], at once. No writer waits for that.
//! - Any other part gives a function. It may wait for the lock of the part, and a part that hangs can hold that for good. So
//!   each look runs on a thread of its own and has a limit, and one that has not come back gets no second one.
//!
//! # The figure a day
//!
//! It is that of the last 24 whole hours, by the boot clock, counted from when the meter was made. Until there are as many
//! it is unknown. The hour that runs is never in it.
//!
//! The meter learns when something was written by [looking](Meter::look). Bytes count in the hour in which they were seen.
//! So when nobody has looked for longer than an hour, as when the machine slept, all of them are in the hour of the next
//! look, and the hours between are empty.
//!
//! Nothing of all this is stored. After a restart it begins again.
//!
//! The design is the performance budget note, `docs/design/performance-budget.md` (AIO-393).

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::clock::{Clock, Moment};
use crate::store::{LockTimes, LongestWaits};

const HOUR: u64 = 3600;

/// How many hours are a day.
const HOURS: usize = 24;

/// How a number was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// It is what happened.
    Counted,
    /// It was worked out from something else, and can be too high or too low.
    Estimated,
    /// It cannot be more, and can be much less.
    AtMost,
}

impl Found {
    /// Its one spelling.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Counted => "counted",
            Self::Estimated => "estimated",
            Self::AtMost => "at_most",
        }
    }
}

/// Why something is not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The node has not run for a day yet.
    TooShort,
    /// The part was asked and did not answer in time, or it has not answered since an earlier look.
    NoAnswer,
    /// The part could not read what it counts from, and so it has missed some.
    NotRead,
}

impl Reason {
    /// Its one spelling.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::TooShort => "too_short",
            Self::NoAnswer => "no_answer",
            Self::NotRead => "not_read",
        }
    }
}

/// A number of bytes with how it was found, or why there is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// The number.
    Known(u64, Found),
    /// There is none. It is not zero.
    Unknown(Reason),
}

/// Such as `4096 counted`, or `unknown too_short`.
impl fmt::Display for Reading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Known(number, found) => write!(f, "{number} {}", found.code()),
            Self::Unknown(reason) => write!(f, "unknown {}", reason.code()),
        }
    }
}

/// How many bytes one writer has written. A clone is the same number, and any thread may add to it.
#[derive(Clone, Debug)]
pub struct Written(Arc<Count>);

#[derive(Debug)]
struct Count {
    found: Found,
    bytes: AtomicU64,
    lost: OnceLock<Reason>,
}

impl Written {
    /// One of a writer that has written nothing. `found` says what its number will be worth.
    #[must_use]
    pub fn of(found: Found) -> Self {
        Self(Arc::new(Count {
            found,
            bytes: AtomicU64::new(0),
            lost: OnceLock::new(),
        }))
    }

    /// Adds what was just written. It waits for nobody.
    pub fn add(&self, bytes: u64) {
        self.0.bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    /// The writer does not know how much it has just written, so nobody knows the number from now on.
    pub fn is_lost(&self, reason: Reason) {
        // The first reason stays.
        let _ = self.0.lost.set(reason);
    }

    /// All of it since the writer began.
    #[must_use]
    pub fn total(&self) -> Reading {
        self.reading(Some(self.0.bytes.load(Ordering::Relaxed)))
    }

    /// `bytes` of this writer, with what they are worth. `None` when it is too early for them.
    fn reading(&self, bytes: Option<u64>) -> Reading {
        match (self.0.lost.get(), bytes) {
            (Some(reason), _) => Reading::Unknown(*reason),
            (None, Some(bytes)) => Reading::Known(bytes, self.0.found),
            (None, None) => Reading::Unknown(Reason::TooShort),
        }
    }
}

/// What a part says when it is asked. Each kind has a type of its own, and only a number says how it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// How long the changes of each crate held the lock of a store since it was opened.
    Held(Vec<LockTimes>, Found),
    /// The longest that a change has waited in each lane of a store since it was opened.
    Waited(LongestWaits, Found),
}

type Ask = Arc<dyn Fn() -> Answer + Send + Sync>;

/// How a part is read.
pub struct Source(Kind);

enum Kind {
    Written {
        written: Written,
        part_of: Option<&'static str>,
        hours: Box<Hours>,
    },
    Asked {
        ask: Ask,
        /// Whether a look has not come back.
        is_out: Arc<AtomicBool>,
    },
}

impl Source {
    /// A writer that adds to `written`.
    #[must_use]
    pub fn written(written: Written) -> Self {
        Self::written_within(written, None)
    }

    /// The same for one whose bytes are in the number of the writer `part_of` as well.
    #[must_use]
    pub fn part_of(part_of: &'static str, written: Written) -> Self {
        Self::written_within(written, Some(part_of))
    }

    fn written_within(written: Written, part_of: Option<&'static str>) -> Self {
        Self(Kind::Written {
            written,
            part_of,
            hours: Box::default(),
        })
    }

    /// A part that says it when `ask` is called, which may wait for a lock of the part. Let it keep nothing open that has to
    /// close before the node ends.
    #[must_use]
    pub fn asked(ask: impl Fn() -> Answer + Send + Sync + 'static) -> Self {
        Self(Kind::Asked {
            ask: Arc::new(ask),
            is_out: Arc::default(),
        })
    }
}

/// The bytes of one writer by the hour.
#[derive(Debug, Default)]
struct Hours {
    /// Those that are over, the last one at the end.
    over: [u64; HOURS],
    /// The one that runs, counted from the first of the meter, and what was seen in it so far.
    hour: u64,
    running: u64,
    /// All that was ever seen.
    seen: u64,
}

impl Hours {
    /// The writer has written `total` in all, as it is seen in `hour`.
    fn see(&mut self, hour: u64, total: u64) {
        let passed = hour.saturating_sub(self.hour);
        // After one more than there is room for, nothing of before is left.
        for _ in 0..passed.min(HOURS as u64 + 1) {
            self.over.rotate_left(1);
            self.over[HOURS - 1] = std::mem::take(&mut self.running);
        }
        self.hour += passed;
        self.running += total.saturating_sub(self.seen);
        self.seen = total;
    }

    /// The last 24 that are over. `None` before there are as many.
    fn day(&self) -> Option<u64> {
        (self.hour >= HOURS as u64).then(|| self.over.iter().sum())
    }
}

/// Every reading of a [`Meter`] at one time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readings {
    /// The civil time from which every total counts, as the clock had it then.
    pub since: SystemTime,
    /// One for each part, in the order in which they were added.
    pub parts: Vec<PartReading>,
}

/// What one part uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartReading {
    /// The name that it was added with.
    pub name: &'static str,
    /// What is known of it.
    pub said: Said,
}

/// What is known of a part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// It writes.
    Written {
        /// How many bytes since the meter was made.
        total: Reading,
        /// How many in the last [24 whole hours](self#the-figure-a-day).
        day: Reading,
        /// The writer whose number has these bytes too. Never add the two.
        part_of: Option<&'static str>,
    },
    /// What it says, or why it says nothing.
    Answered(Result<Answer, Reason>),
}

/// The registry of what the node uses. A clone is the same one.
#[derive(Clone)]
pub struct Meter(Arc<Shared>);

struct Shared {
    clock: Clock,
    since: Moment,
    parts: Mutex<Vec<(&'static str, Source)>>,
}

impl fmt::Debug for Meter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Meter").finish_non_exhaustive()
    }
}

impl Meter {
    /// One without a part, whose hours begin now. Make it when the node starts.
    #[must_use]
    pub fn new(clock: Clock) -> Self {
        Self(Arc::new(Shared {
            since: clock.now(),
            clock,
            parts: Mutex::default(),
        }))
    }

    /// Adds the part `name`, which no other has. What a writer has written before counts too, in the hour that runs.
    pub fn add(&self, name: &'static str, source: Source) {
        self.with(|parts| parts.push((name, source)));
    }

    /// Notes what was written until now, and gives how many whole hours the meter has run. Look about once a second. It
    /// asks no part, so it waits for none.
    pub fn look(&self) -> u64 {
        self.with(|parts| self.see(parts))
    }

    /// Reads every part, and waits for all of them together for `limit` at most. So never call this on a thread that has
    /// anything else to do in time.
    #[must_use]
    pub fn readings(&self, limit: Duration) -> Readings {
        #[expect(
            clippy::disallowed_methods,
            reason = "it measures a wait within the process, on a thread that blocks"
        )]
        let now = Instant::now;
        let until = now() + limit;
        let asked = self.with(|parts| parts.iter().map(|(_, part)| part.ask()).collect::<Vec<_>>());
        let answers = asked.into_iter().map(|answer| {
            let left = until.saturating_duration_since(now());
            answer.and_then(|answer| answer.recv_timeout(left).ok())
        });
        let answers: Vec<_> = answers.collect();
        // Only now, so that a number of bytes is no older than the lines that tell of it. A part that was added meanwhile
        // comes the next time.
        let parts = self.with(|parts| {
            self.see(parts);
            let read = parts.iter().zip(answers);
            let read = read.map(|((name, source), answer)| PartReading {
                name,
                said: source.said(answer),
            });
            read.collect()
        });
        Readings {
            since: self.0.since.civil(),
            parts,
        }
    }

    fn see(&self, parts: &mut [(&'static str, Source)]) -> u64 {
        let now = self.0.clock.now().monotonic();
        let runs = now.checked_duration_since(self.0.since.monotonic());
        let hour = runs.unwrap_or_default().as_secs() / HOUR;
        for (_, source) in parts {
            if let Kind::Written { written, hours, .. } = &mut source.0 {
                hours.see(hour, written.0.bytes.load(Ordering::Relaxed));
            }
        }
        hour
    }

    fn with<T>(&self, does: impl FnOnce(&mut Vec<(&'static str, Source)>) -> T) -> T {
        let parts = self.0.parts.lock();
        // Nothing that is done with it runs code of a part, and no step of it panics halfway.
        does(&mut parts.unwrap_or_else(PoisonError::into_inner))
    }
}

impl Source {
    /// Begins to ask the part, on a thread of its own. `None` when there is none to ask, or when it has not answered the
    /// last time.
    fn ask(&self) -> Option<Receiver<Answer>> {
        /// The look, until it has come back, also with a panic.
        struct Out(Arc<AtomicBool>);

        impl Drop for Out {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }

        let Kind::Asked { ask, is_out } = &self.0 else {
            return None;
        };
        if is_out.swap(true, Ordering::AcqRel) {
            return None;
        }
        let (out, ask) = (Out(Arc::clone(is_out)), Arc::clone(ask));
        let (tell, told) = channel();
        let look = move || {
            let answer = ask();
            drop(out);
            // Nobody waits any more when it took too long.
            let _ = tell.send(answer);
        };
        let thread = thread::Builder::new().name("kelva-meter".to_owned());
        thread.spawn(look).ok().map(|_| told)
    }

    fn said(&self, answer: Option<Answer>) -> Said {
        match &self.0 {
            Kind::Written {
                written,
                part_of,
                hours,
            } => Said::Written {
                total: written.reading(Some(hours.seen)),
                day: written.reading(hours.day()),
                part_of: *part_of,
            },
            Kind::Asked { .. } => Said::Answered(answer.ok_or(Reason::NoAnswer)),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]
mod tests;
