//! How far a reader of the events has got, and whether the store is still the one that it read.

use std::num::NonZeroUsize;

use kelva_faults::event::StoredEvent;
use kelva_faults::reader::{EventReader, Page};
use kelva_faults::store::StoreError;

use crate::event_id::EventId;
use crate::limits::PAGE;

/// How far a reader has got.
///
/// An event that cannot be read does not say which one it is. So the place holds the last one before it that
/// does, and the two together show whether the store is still the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    /// The last event up to here that could be read. It is what a client comes back to, and it is told again
    /// then of those after it that cannot be read.
    pub(crate) landmark: EventId,
    /// The number of the last event up to here.
    pub(crate) number: u64,
}

impl Place {
    /// Right after the event with this id.
    pub(crate) const fn after(id: EventId) -> Self {
        Self {
            landmark: id,
            number: id.sequence(),
        }
    }

    /// The same reader, after it was told that the event with this number cannot be read.
    pub(crate) const fn past_unreadable(self, number: u64) -> Self {
        Self { number, ..self }
    }

    /// After the newest event that the store has now.
    pub(crate) fn newest(events: &EventReader) -> Result<Self, StoreError> {
        let number = newest(events)?;
        let landmark = match look_back(events, number, |_| true)? {
            LookBack::Found(id) => id,
            // So many that cannot be read: a client that comes back begins with the first event. It misses
            // none then.
            LookBack::Further(_) => EventId::Beginning,
        };
        Ok(Self { landmark, number })
    }

    /// The events after this place, oldest first, or `None` when the store is no longer the one that the
    /// reader has read.
    pub(crate) fn those_after(
        self,
        events: &EventReader,
        limit: NonZeroUsize,
    ) -> Result<Option<Page>, StoreError> {
        if !self.is_in(events)? {
            return Ok(None);
        }
        events.after(self.number, limit).map(Some)
    }

    /// Whether the store is still the one that this place is in.
    pub(crate) fn is_in(self, events: &EventReader) -> Result<bool, StoreError> {
        let Self { landmark, number } = self;
        Ok(landmark.is_in(events)?
            && (number == landmark.sequence() || cannot_be_read(events, number)?))
    }
}

/// The number of the newest event, and 0 when there is none.
pub(crate) fn newest(events: &EventReader) -> Result<u64, StoreError> {
    // No event is after this number, so only the count is read.
    Ok(events.after(u64::MAX, NonZeroUsize::MIN)?.newest)
}

/// Whether the event with this number is there and cannot be read.
fn cannot_be_read(events: &EventReader, number: u64) -> Result<bool, StoreError> {
    match events.after(number.saturating_sub(1), NonZeroUsize::MIN) {
        Ok(_) => Ok(false),
        Err(StoreError::Unreadable { sequence, .. }) => Ok(sequence == number),
        Err(error) => Err(error),
    }
}

/// What a look back over the events found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LookBack {
    /// This is the event, or the beginning when there is none.
    Found(EventId),
    /// Not yet. The look goes on from the event with this number.
    Further(u64),
}

/// Looks for the last event up to `number` that is one of `those`. An event that cannot be read is none of
/// them. It takes a hundred steps at most, so that no question holds the store for long.
pub(crate) fn look_back(
    events: &EventReader,
    mut number: u64,
    those: impl Fn(&StoredEvent) -> bool,
) -> Result<LookBack, StoreError> {
    for _ in 0..PAGE.get() {
        let Some(before) = number.checked_sub(1) else {
            return Ok(LookBack::Found(EventId::Beginning));
        };
        match events.after(before, NonZeroUsize::MIN) {
            Ok(page) => {
                if let Some(found) = page.events.first().filter(|stored| those(stored)) {
                    return Ok(LookBack::Found(EventId::of(found)));
                }
            }
            Err(StoreError::Unreadable { .. }) => {}
            Err(error) => return Err(error),
        }
        number = before;
    }
    Ok(LookBack::Further(number))
}
