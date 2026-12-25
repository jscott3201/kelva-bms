//! About how much memory a program and its engines take.
//!
//! The engine does not say it, so it is worked out from the length of the program's text and from how many engines there
//! are now. The figures are those of the performance budget note, `docs/design/performance-budget.md`, "Measured by the
//! engine", which has a seed and one child for graphs of 1.4 to 1.9 KB and for one of 419 KB. Each [`Line`] goes through the
//! middle of the small ones and through the large one.
//!
//! It is an estimate, and too low for two sorts of engine:
//!
//! - One with a long moving window, whose samples take more than its text says. They can take many times as much.
//! - One with a changed parameter, once the host has such: it holds more of the program for itself.

use std::sync::{Arc, Weak};

use super::Program;

/// What something takes for a program whose text has a given length.
struct Line {
    /// Bytes that it takes for any program.
    fixed: u64,
    /// Bytes more for each 1,000 bytes of the text.
    by_text: u64,
}

/// The program as it is held once, which every engine is made from.
const SEED: Line = Line {
    fixed: 4_250,
    by_text: 1_453,
};

/// One engine.
const ENGINE: Line = Line {
    fixed: 1_590,
    by_text: 736,
};

impl Line {
    const fn at(&self, text: u64) -> u64 {
        let more = text.saturating_mul(self.by_text) / 1_000;
        self.fixed.saturating_add(more)
    }
}

/// Tells how much memory a rule's program and its engines take. It keeps none of them alive, and asking it stops nobody
/// who makes an engine or runs one.
#[derive(Clone, Debug)]
pub struct Footprint {
    /// How long the text of the program is.
    text: u64,
    program: Weak<Program>,
    engines: Weak<()>,
}

impl Footprint {
    pub(crate) fn of(program: &Arc<Program>, text: u64) -> Self {
        Self {
            text,
            program: Arc::downgrade(program),
            engines: Arc::downgrade(&program.engines),
        }
    }

    /// About how many bytes the program and the engines that were made from it take now. Zero once all of them are gone.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        let (seeds, engines) = self.held();
        let engines = ENGINE.at(self.text).saturating_mul(engines);
        (SEED.at(self.text) * seeds).saturating_add(engines)
    }

    /// How many there are of the program, one or none, and how many engines. While the program goes there can be one
    /// engine less for a moment.
    pub(crate) fn held(&self) -> (u64, u64) {
        let is_there = self.program.strong_count() > 0;
        let marks = self.engines.strong_count();
        // One of the marks is the program's.
        let engines = marks.saturating_sub(usize::from(is_there));
        (is_there.into(), engines.try_into().unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests;
