//! About how much memory the table takes: the size of its records and the length of each text in them.
//!
//! It is an estimate. What the allocator adds to each piece is not in it, nor are the free places of the tree.

use kelva_base::id::PointId;

use super::{Entry, LatestValues, Refused, Slot};
use crate::point::Point;
use crate::sample::{BadCause, Value};
use crate::text::FieldText;

/// The two counts that stand before whatever is shared.
pub(crate) const SHARED: usize = 2 * size_of::<usize>();

/// What a text takes beside the record that has it.
pub(crate) fn of_text(text: &FieldText) -> usize {
    SHARED + text.as_str().len()
}

/// The same for a value: nothing, unless it is a text.
pub(crate) fn of_value(value: &Value) -> usize {
    match value {
        Value::Text(text) => of_text(text),
        Value::Number(_) | Value::Boolean(_) | Value::Multistate(_) => 0,
    }
}

impl LatestValues {
    /// About how many bytes of memory the points and what is known of them take now. It goes from one point to the next,
    /// as [`read_many`](Self::read_many) does, and holds up a writer no longer than a reader of that point.
    #[must_use]
    pub fn memory(&self) -> u64 {
        let slots = self.0.slots.values();
        let bytes: usize = slots.map(|slot| slot.latest().bytes()).sum();
        bytes.try_into().unwrap_or(u64::MAX)
    }
}

impl Entry {
    /// What the table holds for the point.
    fn bytes(&self) -> usize {
        let records = size_of::<(PointId, Slot)>() + size_of::<Self>() + size_of::<Point>();
        let down = self.down.as_ref().map(|mark| of_text(&mark.reason));
        let last = self.last.as_ref().map(|sample| match &sample.value {
            Ok(passed) => of_value(&passed.value),
            Err(Refused { cause, last_good }) => {
                let cause = match cause {
                    BadCause::Unreadable(text) | BadCause::PublisherSaysBad(text) => of_text(text),
                    BadCause::WrongKind { .. }
                    | BadCause::NotFinite
                    | BadCause::OutOfRange
                    | BadCause::TextTooLong => 0,
                };
                let last_good = last_good.as_ref();
                cause + last_good.map_or(0, |(passed, _)| of_value(&passed.value))
            }
        });
        let texts = of_text(&self.point.name) + down.unwrap_or(0) + last.unwrap_or(0);
        // The entry and the point are each shared.
        records + 2 * SHARED + texts
    }
}

#[cfg(test)]
mod tests;
