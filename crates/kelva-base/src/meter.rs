//! What the node uses itself: the bytes that it writes, the memory that it takes, and what its parts say when they are
//! asked.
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
//!   each look runs on a thread of its own and has a limit, and one that has not come back gets no second one. Whoever asks
//!   meanwhile waits for the same look. Of memory it has no answer when the reading that the look began for has given up,
//!   because all of it is to be of one time.
//!
//! # Memory
//!
//! A part works out how much it takes from what it holds, or from its limits. Nobody can count that to the byte, so there is
//! no way to add one that says [`Found::Counted`]. Beside the parts each reading has the [memory](Memory) of the whole
//! process, and what is left of it without them.
//!
//! # The figure a day
//!
//! It is that of the last 24 whole hours, by the boot clock, counted from when the meter was made. Until there are as many
//! it is unknown. The hour that runs is never in it. A writer that is added within the first hour counts as there from the
//! beginning, as those of a start are. For a later one the 24 begin with the next hour.
//!
//! The meter learns when something was written by [looking](Meter::look). Bytes count in the hour in which they were seen.
//! So when nobody has looked for longer than an hour, as when the machine slept, all of them are in the hour of the next
//! look, and the hours between are empty.
//!
//! Nothing of all this is stored. After a restart it begins again.
//!
//! The design is the performance budget note, `docs/design/performance-budget.md` (AIO-393).

mod flash;
mod late_starts;
mod memory;
mod starts;

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub use self::flash::{Flash, LifeUsed, PreEndOfLife, Wear};
pub use self::late_starts::LateStarts;
pub use self::memory::Memory;
pub use self::starts::Starts;
use crate::clock::{Clock, Moment, MonotonicTime};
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
    /// What the number comes from could not be read, so a count has missed some, or there is none.
    NotRead,
    /// The operating system does not say it in a way that the node knows. Linux does.
    NotOnThisSystem,
    /// The device does not say it, or not in a way that the node knows.
    NotSupported,
    /// The operating system says it only to a process with administrative rights, which the node never has.
    NeedsPrivilege,
    /// The parts together say more than the whole. An estimate among them is too high, or the operating system has swapped
    /// some of the memory out, which the whole leaves out and no part knows of.
    PartsSayMore,
}

impl Reason {
    /// Its one spelling.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::TooShort => "too_short",
            Self::NoAnswer => "no_answer",
            Self::NotRead => "not_read",
            Self::NotOnThisSystem => "not_on_this_system",
            Self::NotSupported => "not_supported",
            Self::NeedsPrivilege => "needs_privilege",
            Self::PartsSayMore => "parts_say_more",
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
    is_estimated: AtomicBool,
    lost: OnceLock<Reason>,
}

impl Written {
    /// One of a writer that has written nothing. `found` says what its number will be worth.
    #[must_use]
    pub fn of(found: Found) -> Self {
        Self(Arc::new(Count {
            found,
            bytes: AtomicU64::new(0),
            is_estimated: AtomicBool::new(false),
            lost: OnceLock::new(),
        }))
    }

    /// Adds what was just written. It waits for nobody.
    pub fn add(&self, bytes: u64) {
        // Whoever sees them sees what was said of them before.
        self.0.bytes.fetch_add(bytes, Ordering::Release);
    }

    /// The writer can only estimate what it adds next, so its whole number is [`Found::Estimated`] from now on.
    pub fn is_estimated(&self) {
        self.0.is_estimated.store(true, Ordering::Relaxed);
    }

    /// The writer does not know how much it has just written, so nobody knows the number from now on.
    pub fn is_lost(&self, reason: Reason) {
        // The first reason stays.
        let _ = self.0.lost.set(reason);
    }

    /// All of it since the writer began.
    #[must_use]
    pub fn total(&self) -> Reading {
        self.reading(Some(self.0.bytes.load(Ordering::Acquire)))
    }

    /// `bytes` of this writer, with what they are worth. `None` when it is too early for them.
    fn reading(&self, bytes: Option<u64>) -> Reading {
        let found = if self.0.is_estimated.load(Ordering::Relaxed) {
            Found::Estimated
        } else {
            self.0.found
        };
        match (self.0.lost.get(), bytes) {
            (Some(reason), _) => Reading::Unknown(*reason),
            (None, Some(bytes)) => Reading::Known(bytes, found),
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
    /// How often the node has started within an hour, or why nobody can say.
    Starts(Result<Starts, Reason>),
    /// How worn the flash is that holds the data of the node.
    Flash(Flash),
    /// How late the frames of each scan thread have started.
    LateStarts(Vec<LateStarts>),
}

/// How a part is read.
pub struct Source(Kind);

enum Kind {
    Written {
        written: Written,
        part_of: Option<&'static str>,
        hours: Box<Hours>,
    },
    Asked(Arc<Asked>),
}

struct Asked {
    ask: Box<dyn Fn() -> Said + Send + Sync>,
    /// What is known of the part when it does not answer.
    silent: Said,
    looks: Mutex<Looks>,
    is_back: Condvar,
}

/// The looks at one part. There is one at a time.
#[derive(Default)]
struct Looks {
    is_out: bool,
    /// Until when the reading that the last one began for waits for it.
    awaited_until: Option<Instant>,
    /// How many have come back, and what the last of them has brought. `None` when it has failed.
    back: u64,
    answer: Option<Said>,
    /// The last flash with its flag up, without the figures. That is said of a silent part, because the flag stays.
    flagged: Option<Flash>,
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
        let silent = Said::Answered(Err(Reason::NoAnswer));
        Self::by(move || Said::Answered(Ok(ask())), silent)
    }

    /// The memory of a part that works out from what it holds how many bytes that takes. `ask` is called as in
    /// [`asked`](Self::asked), and what holds there holds here. It may take a lock of the part for as long as a count takes.
    #[must_use]
    pub fn estimated(ask: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        Self::memory(Found::Estimated, ask)
    }

    /// The same for a part that knows only its limits, and how many bytes it can take with them. It is not in what the
    /// parts [say together](Memory::not_accounted).
    #[must_use]
    pub fn at_most(ask: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        Self::memory(Found::AtMost, ask)
    }

    fn memory(found: Found, ask: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        let silent = Said::Memory(Reading::Unknown(Reason::NoAnswer));
        Self::by(move || Said::Memory(Reading::Known(ask(), found)), silent)
    }

    fn by(ask: impl Fn() -> Said + Send + Sync + 'static, silent: Said) -> Self {
        Self(Kind::Asked(Arc::new(Asked {
            ask: Box::new(ask),
            silent,
            looks: Mutex::default(),
            is_back: Condvar::new(),
        })))
    }
}

/// The bytes of one writer by the hour.
#[derive(Debug, Default)]
struct Hours {
    /// Those that are over, the last one at the end.
    over: [u64; HOURS],
    /// The first that may be in a day, counted from the first of the meter.
    first: u64,
    /// The one that runs, and what was seen in it so far.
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
        (self.hour >= self.first + HOURS as u64).then(|| self.over.iter().sum())
    }
}

/// Every reading of a [`Meter`] at one time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readings {
    /// The civil time from which every total counts, as the clock had it then.
    pub since: SystemTime,
    /// One for each part, in the order in which they were added.
    pub parts: Vec<PartReading>,
    /// The memory of the process, read right after `parts` had answered. A part whose memory was still being looked at for a
    /// reading that had given up before this one began has no answer in it, because the old number does not belong beside this
    /// total.
    ///
    /// Of two readings at the same time, the second can have a number from the look that the first began, from before it began
    /// itself. So a number is older than this total by less than the limits of both together. The node reads with one second,
    /// so by less than two. Whoever reads with a longer limit has to think again whether the two still belong together.
    pub memory: Memory,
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
    /// How many bytes of memory it takes now, never [counted](Found::Counted).
    Memory(Reading),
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

    /// When it was made, by the boot clock.
    #[must_use]
    pub fn began(&self) -> MonotonicTime {
        self.0.since.monotonic()
    }

    /// Adds the part `name`, which no other has. What a writer has written before counts too, in the hour that runs.
    pub fn add(&self, name: &'static str, mut source: Source) {
        if let Kind::Written { hours, .. } = &mut source.0 {
            // One that began within an hour does not have the whole of it.
            let hour = self.hour();
            hours.first = if hour == 0 { 0 } else { hour + 1 };
        }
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
        let asked = |(_, source): &(_, Source)| match &source.0 {
            Kind::Asked(asked) => Some(Arc::clone(asked)),
            Kind::Written { .. } => None,
        };
        let asked: Vec<_> = self.with(|parts| parts.iter().map(asked).collect());
        // All of them begin before the first one is waited for, and nobody waits for the registry meanwhile.
        let looks = asked
            .into_iter()
            .map(|asked| asked.and_then(|asked| Some((asked.look(now(), until)?, asked))));
        let looks: Vec<_> = looks.collect();
        let answers = looks.into_iter().map(|look| {
            let left = until.saturating_duration_since(now());
            look.and_then(|(before, asked)| asked.answer_after(before, left))
        });
        let answers: Vec<_> = answers.collect();
        // Only now, so that a number of bytes is no older than the lines that tell of it. A part that was added meanwhile
        // comes the next time.
        let parts: Vec<_> = self.with(|parts| {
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
            memory: Memory::beside(&parts),
            parts,
        }
    }

    /// How many whole hours it has run.
    fn hour(&self) -> u64 {
        let now = self.0.clock.now().monotonic();
        let runs = now.checked_duration_since(self.0.since.monotonic());
        runs.unwrap_or_default().as_secs() / HOUR
    }

    fn see(&self, parts: &mut [(&'static str, Source)]) -> u64 {
        let hour = self.hour();
        for (_, source) in parts {
            if let Kind::Written { written, hours, .. } = &mut source.0 {
                hours.see(hour, written.0.bytes.load(Ordering::Acquire));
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

impl Asked {
    /// Begins a look on a thread of its own for a reading that waits `until` then, unless one has not come back. Gives how
    /// many had come back before. Or nothing when the one that is out is about memory and the reading that it began for has
    /// given up: what it brings was true earlier. A reading that has only joined it makes it no younger.
    fn look(self: &Arc<Self>, now: Instant, until: Instant) -> Option<u64> {
        /// The look, until it is over: also with a panic, and when there is no thread for it.
        struct Out(Arc<Asked>, Option<Said>);

        impl Drop for Out {
            fn drop(&mut self) {
                let looks = &mut *self.0.looks();
                looks.is_out = false;
                looks.back += 1;
                looks.answer = self.1.take();
                if let Some(Said::Answered(Ok(Answer::Flash(flash)))) = &looks.answer
                    && flash.is_flagged
                {
                    let wear = Err(Reason::NoAnswer);
                    looks.flagged = Some(Flash {
                        wear,
                        ..flash.clone()
                    });
                }
                self.0.is_back.notify_all();
            }
        }

        let mut looks = self.looks();
        let before = looks.back;
        if looks.is_out {
            let is_awaited = looks.awaited_until.is_some_and(|until| now < until);
            return (is_awaited || !matches!(self.silent, Said::Memory(_))).then_some(before);
        }
        (looks.is_out, looks.awaited_until) = (true, Some(until));
        drop(looks);
        let mut out = Out(Arc::clone(self), None);
        let look = move || out.1 = Some((out.0.ask)());
        let thread = thread::Builder::new().name("kelva-meter".to_owned());
        drop(thread.spawn(look));
        Some(before)
    }

    /// What the part has said since as many looks as `before` had come back. Waits for it for `limit` at most.
    fn answer_after(&self, before: u64, limit: Duration) -> Option<Said> {
        let is_out = |looks: &mut Looks| looks.back == before;
        let waited = self.is_back.wait_timeout_while(self.looks(), limit, is_out);
        let (looks, waited) = waited.unwrap_or_else(PoisonError::into_inner);
        let answer = looks.answer.clone();
        answer.filter(|_| !waited.timed_out())
    }

    fn looks(&self) -> MutexGuard<'_, Looks> {
        // No code of a part runs with it.
        self.looks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Source {
    fn said(&self, answer: Option<Said>) -> Said {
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
            Kind::Asked(asked) => answer.unwrap_or_else(|| match &asked.looks().flagged {
                Some(flash) => Said::Answered(Ok(Answer::Flash(flash.clone()))),
                None => asked.silent.clone(),
            }),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]
mod tests;
