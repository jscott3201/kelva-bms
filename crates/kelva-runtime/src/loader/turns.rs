//! Which loader works, and what becomes of the program that it is at.
//!
//! Both are in one word, so an order is done or given up and never both, and whoever gives a loader up waits for nothing.
//! That one is the supervisor of the node, and a loader that hangs may hold any lock.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crate::rule::ProgramKey;

/// The part of the word that has the [place](Marked::place) of a program. The number of the turn is in the rest.
const PROGRAM: u64 = u32::MAX as u64;

/// The turns of the loaders of one book. One that a loader began ends when the next one begins, or when somebody
/// [ends](Self::end) it.
#[derive(Debug, Default)]
pub(super) struct Turns {
    /// The number of the turn that goes on, and the program that its loader is at. The place is 0 between two orders.
    word: AtomicU64,
    /// One for each revision of a program that anybody ordered an engine of. None is ever taken away, and each has its
    /// place by its order.
    marks: OnceLock<Mark>,
}

/// The number of a turn, as it is in the word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Number(u64);

/// Whether a revision of a program has hung a loader. Every instance of it has the same one, and reads it as one flag.
#[derive(Clone, Debug)]
pub(crate) struct Mark(Arc<Marked>);

#[derive(Debug)]
struct Marked {
    key: ProgramKey,
    place: u64,
    is_set: AtomicBool,
    next: OnceLock<Mark>,
}

impl Mark {
    /// Whether a loader was given up, or ended, while it made an engine of this program. It stays so.
    pub(crate) fn is_set(&self) -> bool {
        self.0.is_set.load(Ordering::Acquire)
    }
}

impl Turns {
    /// Gives the mark of this revision. It goes through all of them, so ask once for each instance and not in a frame.
    pub(super) fn mark(&self, key: ProgramKey) -> Mark {
        let mut at = &self.marks;
        let mut place = 1;
        loop {
            let mark = at.get_or_init(|| {
                Mark(Arc::new(Marked {
                    key,
                    place,
                    is_set: AtomicBool::new(false),
                    next: OnceLock::new(),
                }))
            });
            if mark.0.key == key {
                return mark.clone();
            }
            at = &mark.0.next;
            place += 1;
        }
    }

    /// Ends the turn that goes on, and begins another, which can be one without a loader. The program that the loader was
    /// at has its mark from here on. It takes no lock and waits for nobody.
    pub(super) fn end(&self) -> Number {
        let next = |word: u64| (word | PROGRAM).wrapping_add(1);
        let word = self.word.update(Ordering::AcqRel, Ordering::Acquire, next);
        let place = word & PROGRAM;
        let mut at = self.marks.get();
        while let Some(Mark(mark)) = at {
            if mark.place == place {
                mark.is_set.store(true, Ordering::Release);
            }
            at = mark.next.get();
        }
        Number(next(word))
    }

    /// Whether another turn has begun since this one.
    pub(super) fn is_over(&self, turn: Number) -> bool {
        self.word.load(Ordering::Acquire) & !PROGRAM != turn.0
    }

    /// The loader of this turn is at this program from here on. Gives false when its turn is over, and the program has no
    /// mark for it then.
    #[must_use]
    pub(super) fn takes(&self, turn: Number, program: &Mark) -> bool {
        self.goes_from(turn.0, turn.0 | program.0.place)
    }

    /// The loader of this turn has done with this program. Gives false when its turn was over before. The program has its
    /// mark then, and what was made of it goes to nobody.
    #[must_use]
    pub(super) fn is_done(&self, turn: Number, program: &Mark) -> bool {
        self.goes_from(turn.0 | program.0.place, turn.0)
    }

    fn goes_from(&self, before: u64, after: u64) -> bool {
        let (done, not) = (Ordering::AcqRel, Ordering::Acquire);
        self.word.compare_exchange(before, after, done, not).is_ok()
    }
}
