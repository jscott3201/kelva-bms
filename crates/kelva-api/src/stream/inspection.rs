//! Looks for events that are there and cannot be read.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use kelva_faults::event::StoredEvent;
use kelva_faults::reader::EventReader;
use kelva_faults::store::StoreError;

use crate::event_id::EventId;
use crate::limits::PAGE;
use crate::place::{LookBack, Place, look_back, newest};

/// Reads the events since the start of the node over and over, a page at a time, and remembers those that
/// cannot be read.
///
/// An event can go bad on the disk long after it was stored, and nobody hears of that who does not read it. A
/// client that begins with now gets the last events alone, and a fault before them would be gone without a
/// word.
#[derive(Clone, Debug, Default)]
pub(crate) struct Inspection {
    stage: Stage,
    /// The numbers of those that could not be read the last time.
    unreadable: BTreeSet<u64>,
}

#[derive(Clone, Copy, Debug, Default)]
enum Stage {
    /// Nothing was looked at yet, or the events are no longer the same.
    #[default]
    New,
    /// Looks for the first event since the start of the node, back from the one with this number.
    Search(u64),
    /// Reads on from `reached`, and at the end again from `start`.
    Round { start: Place, reached: Place },
}

impl Inspection {
    /// How many events cannot be read, as far as is known.
    pub(crate) fn unreadable(&self) -> u64 {
        // It never saturates: each one is in memory.
        u64::try_from(self.unreadable.len()).unwrap_or(u64::MAX)
    }

    /// Looks at some more events, about a page of them. `is_older` tells whether an event is from before the
    /// start of the node.
    pub(crate) fn go_on(
        &mut self,
        events: &EventReader,
        is_older: impl Fn(&StoredEvent) -> bool,
    ) -> Result<(), StoreError> {
        let (start, mut reached) = match self.stage {
            Stage::Round { start, reached } => (start, reached),
            Stage::New | Stage::Search(_) => {
                let from = match self.stage {
                    Stage::Search(from) => from,
                    _ => newest(events)?,
                };
                match look_back(events, from, is_older)? {
                    LookBack::Found(id) => (Place::after(id), Place::after(id)),
                    LookBack::Further(from) => {
                        self.stage = Stage::Search(from);
                        return Ok(());
                    }
                }
            }
        };
        let mut left = PAGE.get();
        while let Some(limit) = NonZeroUsize::new(left) {
            match reached.those_after(events, limit) {
                Ok(Some(page)) => {
                    let Some(last) = page.events.last() else {
                        // The end. What it knows of after this is no longer there.
                        self.unreadable.split_off(&(reached.number + 1));
                        reached = start;
                        break;
                    };
                    // A page ends before an event that cannot be read, so all up to its last one can be.
                    let next = Place::after(EventId::of(last));
                    self.unreadable
                        .retain(|number| !(reached.number + 1..=next.number).contains(number));
                    reached = next;
                    left = left.saturating_sub(page.events.len());
                }
                Ok(None) => {
                    // What it found stays until it was looked at again.
                    self.stage = Stage::New;
                    return Ok(());
                }
                Err(StoreError::Unreadable { sequence, .. }) => {
                    self.unreadable.insert(sequence);
                    reached = reached.past_unreadable(sequence);
                    left -= 1;
                }
                Err(error) => return Err(error),
            }
        }
        self.stage = Stage::Round { start, reached };
        Ok(())
    }
}
