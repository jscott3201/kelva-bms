//! What names an event to a client that goes on from it.

use std::fmt;
use std::num::NonZeroUsize;
use std::time::{SystemTime, UNIX_EPOCH};

use kelva_faults::event::StoredEvent;
use kelva_faults::reader::{EventReader, Page};
use kelva_faults::store::StoreError;

/// A place among the events, as a client gives it back.
///
/// The number of an event alone does not name it. A store that was replaced by an older copy of itself gives
/// the numbers after it a second time, to other events, and a client that went on from its number would miss
/// them without a sign. So the text holds the session and the time of reading as well, and the node compares
/// all three.
///
/// It is made of digits, dots and at most one minus, so it is safe in a header, a query and a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EventId {
    /// Before the first event, in any store.
    Beginning,
    /// This event.
    Event {
        sequence: u64,
        session: u64,
        /// Microseconds since 1970, as the store holds them.
        read_at_us: i128,
    },
    /// An event with this number is there and cannot be read, so nothing can tell it from another. The node
    /// does not know this id when it comes back, and the client starts again.
    Unreadable(u64),
}

impl EventId {
    pub(crate) fn of(stored: &StoredEvent) -> Self {
        Self::Event {
            sequence: stored.sequence,
            session: stored.event.session,
            read_at_us: micros(stored.event.read_at),
        }
    }

    /// `None` for a text that the node never gave, and for that of an event that could not be read.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let id = if text == "0" {
            Self::Beginning
        } else {
            let mut parts = text.split('.');
            let id = Self::Event {
                sequence: parts.next()?.parse().ok()?,
                session: parts.next()?.parse().ok()?,
                read_at_us: parts.next()?.parse().ok()?,
            };
            if parts.next().is_some() {
                return None;
            }
            id
        };
        // One spelling only: no sign and no zero in front.
        (id.to_string() == text).then_some(id)
    }

    /// The number of the event. The events to go on with are those after it.
    pub(crate) const fn sequence(self) -> u64 {
        match self {
            Self::Beginning => 0,
            Self::Event { sequence, .. } | Self::Unreadable(sequence) => sequence,
        }
    }

    /// Whether the store has this very event, so that those after it are the ones that a client has not seen.
    pub(crate) fn is_in(self, events: &EventReader) -> Result<bool, StoreError> {
        let before = match self {
            Self::Beginning => return Ok(true),
            Self::Unreadable(_) => return Ok(false),
            Self::Event { sequence: 0, .. } => return Ok(false),
            Self::Event { sequence, .. } => sequence - 1,
        };
        match events.after(before, NonZeroUsize::MIN) {
            Ok(page) => Ok(page.events.first().map(Self::of) == Some(self)),
            Err(StoreError::Unreadable { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// The events after this one, oldest first, or `None` when the store is no longer the one that this id is
    /// from. An event that cannot be read is known by its number alone here.
    pub(crate) fn those_after(
        self,
        events: &EventReader,
        limit: NonZeroUsize,
    ) -> Result<Option<Page>, StoreError> {
        let is_known = matches!(self, Self::Unreadable(_)) || self.is_in(events)?;
        if !is_known {
            return Ok(None);
        }
        let page = events.after(self.sequence(), limit)?;
        Ok((page.newest >= self.sequence()).then_some(page))
    }

    /// The id of the newest event that the store has now.
    pub(crate) fn newest(events: &EventReader) -> Result<Self, StoreError> {
        let newest = newest(events)?;
        let Some(before) = newest.checked_sub(1) else {
            return Ok(Self::Beginning);
        };
        match events.after(before, NonZeroUsize::MIN) {
            Ok(page) => Ok(page.events.first().map_or(Self::Beginning, Self::of)),
            Err(StoreError::Unreadable { sequence, .. }) => Ok(Self::Unreadable(sequence)),
            Err(error) => Err(error),
        }
    }
}

/// The number of the newest event, and 0 when there is none.
pub(crate) fn newest(events: &EventReader) -> Result<u64, StoreError> {
    // No event is after this number, so only the count is read.
    Ok(events.after(u64::MAX, NonZeroUsize::MIN)?.newest)
}

impl fmt::Display for EventId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Beginning => f.write_str("0"),
            Self::Event {
                sequence,
                session,
                read_at_us,
            } => write!(f, "{sequence}.{session}.{read_at_us}"),
            Self::Unreadable(sequence) => write!(f, "{sequence}.unreadable"),
        }
    }
}

/// The store keeps whole microseconds, so nothing is cut off here.
fn micros(time: SystemTime) -> i128 {
    let micros = |nanos: u128| i128::try_from(nanos / 1000).unwrap_or(i128::MAX);
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => micros(since.as_nanos()),
        Err(before) => -micros(before.duration().as_nanos()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_has_one_spelling_and_comes_back_from_it() {
        for text in [
            "0",
            "1.1.0",
            "7.2.1800000000000000",
            "18446744073709551615.1.-1",
        ] {
            let id = EventId::parse(text).map(|id| id.to_string());
            assert_eq!(id.as_deref(), Some(text));
        }
        for text in [
            "",
            " ",
            "7",
            "7.2",
            "7.2.",
            "07.2.1",
            "+7.2.1",
            "7.2.+1",
            "7.2.-0",
            "7.2.01",
            "7.2.1.",
            "7.2.1.4",
            "00",
            "-1.2.3",
            "7.2.1 ",
            "7,2,1",
            "18446744073709551616.1.1",
            "7.unreadable",
            "NaN",
            "7.2.1e3",
            "٧.2.1",
            "7.2.1\n8.2.1",
        ] {
            assert_eq!(EventId::parse(text), None, "{text:?}");
        }
    }
}
