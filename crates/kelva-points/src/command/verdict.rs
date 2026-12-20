//! What was read in a slot, and what it means for a claim.
//!
//! These are the only places where the node decides whose value a slot holds. They ask nobody and change
//! nothing.
//!
//! **A value is the node's when it is exactly one that the node knows of:** the one that was sent, and beside
//! it the one that the device reported after it had taken the write, if that is another. A device may report
//! one number and hold the other, and to leave the node's own value on the equipment is worse than to release
//! the same value of somebody else. Any other value is somebody else's, and so is one that cannot be read. A
//! device may even report that a number is none. That is the node's too when it is the same to the last bit,
//! or else nobody could end it.
//!
//! A number that the slot held right before the write is never taken for what the device made of the one that
//! was sent. It says only that the slot is as it was.
//!
//! **Only the value that was sent proves that the write has landed.** Another number right after it counts as what
//! the device made of it, and the claim is in force. But somebody else may have written it while the write is
//! still on its way. So on a device that rounds, a claim is in force at once, and for as long as a request may be
//! on its way nothing new is written to its slot and a release of it is not over.
//!
//! Some cases cannot be told apart by anybody, because a slot does not say who wrote to it:
//!
//! - another system that writes the same value to the same slot;
//! - another system that writes a number between the device's answer to the write and the first read that
//!   follows it. It looks like a device that rounded the number;
//! - a device that rounded the number when no read of that time succeeded: it may as well be the number of
//!   another system. It is left alone.

use kelva_drivers::contract::{self, Levels};

use super::claim::{Answered, EndCause, Slot};
use crate::sample::Value;
use crate::text::FieldText;

/// What a claim turns out to be.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Verdict {
    /// It is in force, and this value is in its slot.
    InForce(Value),
    /// It is not in force, for this reason.
    Gone(EndCause),
    /// It never was in force, for this reason. Its slot still holds the value of the claim that it was to
    /// take the place of, so that one is in force.
    EarlierInForce(EndCause),
}

/// What is known of a claim before its slot is read.
#[derive(Clone, Copy, Debug)]
pub(super) struct Known<'a> {
    /// The value that was sent.
    pub(super) sent: &'a Value,
    /// The value that was found in the slot when the claim was seen there for the first time. `None` when it
    /// never was.
    pub(super) found: Option<&'a Value>,
    /// The values of the claim whose place it takes, until it was seen in the slot itself.
    pub(super) earlier: [Option<&'a Value>; 2],
    /// What the slot held right before the write. `None` when the node stopped before it could record it.
    pub(super) before: Option<&'a Slot>,
    /// What the device said to the write.
    pub(super) answer: Option<&'a Answered>,
}

impl Known<'_> {
    /// The values in the slot that are the node's.
    pub(super) fn ours(&self) -> Vec<Value> {
        let own = self.found.into_iter().chain([self.sent]);
        let mut ours: Vec<Value> = Vec::new();
        for value in own.chain(self.unsettled()) {
            if !ours.iter().any(|known| is_same(known, value)) {
                ours.push(value.clone());
            }
        }
        ours
    }

    /// The values of the claim before, while this one was not seen in the slot.
    fn unsettled(&self) -> impl Iterator<Item = &Value> {
        let earlier = self.earlier.into_iter().flatten();
        earlier.filter(|_| self.found.is_none())
    }

    /// Whether `slot` holds a value of the node.
    pub(super) fn is_ours(&self, slot: &Slot) -> bool {
        self.ours().iter().any(|ours| holds(slot, ours))
    }

    /// Whether the slot held the same as `slot` right before the write. It proves nothing for the write then.
    pub(super) fn was_there(&self, slot: &Slot) -> bool {
        match (self.before, slot) {
            (Some(Slot::Holds(before)), _) => holds(slot, before),
            (Some(before), _) => before == slot,
            // The driver writes only over what it was told is the node's, or into an empty slot.
            (None, Slot::Empty) => true,
            (None, _) => self
                .earlier
                .into_iter()
                .flatten()
                .any(|one| holds(slot, one)),
        }
    }

    /// Whether `slot` proves that the write has landed: it holds the very value that was sent, and did not before.
    /// Another number may be what the device made of it, and may as well be the one of somebody else.
    pub(super) fn proves_landing(&self, slot: &Slot) -> bool {
        holds(slot, self.sent) && !self.was_there(slot)
    }

    /// What `slot` means, when that is the first that was read after the device had taken the write, and not
    /// long after.
    pub(super) fn right_after_the_write(&self, slot: &Slot) -> Verdict {
        match slot {
            // The device took the write, and this is what it made of the number.
            Slot::Holds(value @ Value::Number(_))
                if self.answer == Some(&Answered::Accepted) && !self.was_there(slot) =>
            {
                Verdict::InForce(value.clone())
            }
            _ => self.later(slot),
        }
    }

    /// What `slot` means, when it was read at any later time.
    pub(super) fn later(&self, slot: &Slot) -> Verdict {
        let is_own = holds(slot, self.sent) || self.found.is_some_and(|found| holds(slot, found));
        let is_earlier = self.unsettled().any(|earlier| holds(slot, earlier));
        let not_there = match self.answer {
            Some(Answered::Accepted | Answered::Refused(_)) => EndCause::WriteFailed,
            Some(Answered::Nothing) | None => EndCause::WriteNotConfirmed,
        };
        let is_refused = matches!(self.answer, Some(Answered::Refused(_)));
        match slot {
            // A device that refused has not changed the slot.
            _ if is_refused && is_earlier => Verdict::EarlierInForce(not_there),
            Slot::Holds(value) if is_own => Verdict::InForce(value.clone()),
            _ if is_earlier => Verdict::EarlierInForce(not_there),
            Slot::Empty if self.found.is_some() => Verdict::Gone(EndCause::Lost),
            Slot::Empty => Verdict::Gone(not_there),
            _ => Verdict::Gone(EndCause::ReplacedByAnotherWriter),
        }
    }
}

/// Whether `slot` holds `value`.
fn holds(slot: &Slot, value: &Value) -> bool {
    matches!(slot, Slot::Holds(held) if is_same(held, value))
}

/// Whether two values are the same. What is not a number is equal to nothing, and the same when its bits are.
fn is_same(one: &Value, other: &Value) -> bool {
    match (one, other) {
        (Value::Number(one), Value::Number(other)) if one.is_nan() => {
            one.to_bits() == other.to_bits()
        }
        _ => one == other,
    }
}

/// What `levels` says of `slot`.
pub(super) fn slot_of(levels: &Levels, slot: u8) -> Slot {
    match levels.at(Some(slot)) {
        None => Slot::Empty,
        Some(held) => held_by(held),
    }
}

/// What a slot that is in use holds.
pub(super) fn held_by<E>(held: &Result<contract::Value, E>) -> Slot {
    match held {
        Ok(value) => Slot::Holds(from_device(value)),
        Err(_) => Slot::Unreadable,
    }
}

/// A value in the terms of the node. Its unit stays the same.
pub(super) fn from_device(value: &contract::Value) -> Value {
    match value {
        contract::Value::Number(number) => Value::Number(*number),
        contract::Value::Boolean(state) => Value::Boolean(*state),
        contract::Value::Multistate(state) => Value::Multistate(*state),
        contract::Value::Text(text) => Value::Text(FieldText::new(text.uncleaned())),
    }
}

/// A value in the terms of a driver. `None` for a text, which nobody can write.
pub(super) fn to_device(value: &Value) -> Option<contract::Value> {
    Some(match value {
        Value::Number(number) => contract::Value::Number(*number),
        Value::Boolean(state) => contract::Value::Boolean(*state),
        Value::Multistate(state) => contract::Value::Multistate(*state),
        Value::Text(_) => return None,
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const SENT: Value = Value::Number(21.0);
    const EARLIER: Value = Value::Number(18.0);
    const ROUNDED: Value = Value::Number(20.5);

    const EMPTY: Slot = Slot::Empty;

    /// A write into an empty slot, or over the value of an earlier claim.
    fn unseen<'a>(answer: Option<&'a Answered>, earlier: Option<&'a Value>) -> Known<'a> {
        Known {
            sent: &SENT,
            found: None,
            earlier: [earlier, None],
            before: earlier.is_none().then_some(&EMPTY),
            answer,
        }
    }

    #[test]
    fn what_a_write_came_to_follows_from_the_slot_and_the_answer() {
        use EndCause::{ReplacedByAnotherWriter, WriteFailed, WriteNotConfirmed};
        use Verdict::{EarlierInForce, Gone, InForce};

        let accepted = Some(&Answered::Accepted);
        let refused = Answered::Refused("no".to_owned());
        let refused = Some(&refused);
        let nothing = Some(&Answered::Nothing);
        let foreign = Value::Number(55.0);
        let holds = |value: &Value| Slot::Holds(value.clone());
        for (answer, earlier, slot, expected) in [
            (accepted, None, holds(&SENT), InForce(SENT)),
            (accepted, None, holds(&ROUNDED), InForce(ROUNDED)),
            (accepted, Some(&EARLIER), holds(&ROUNDED), InForce(ROUNDED)),
            // What was there before is not what the device made of the number.
            (
                accepted,
                Some(&EARLIER),
                holds(&EARLIER),
                EarlierInForce(WriteFailed),
            ),
            (accepted, Some(&SENT), holds(&SENT), InForce(SENT)),
            (accepted, None, Slot::Empty, Gone(WriteFailed)),
            (
                accepted,
                None,
                Slot::Unreadable,
                Gone(ReplacedByAnotherWriter),
            ),
            (refused, None, Slot::Empty, Gone(WriteFailed)),
            (
                refused,
                Some(&EARLIER),
                holds(&EARLIER),
                EarlierInForce(WriteFailed),
            ),
            // The same value as before, refused: the later claim did not get its time.
            (
                refused,
                Some(&SENT),
                holds(&SENT),
                EarlierInForce(WriteFailed),
            ),
            (
                refused,
                None,
                holds(&foreign),
                Gone(ReplacedByAnotherWriter),
            ),
            // An error, and the value is there all the same. It has to be released in the end.
            (refused, None, holds(&SENT), InForce(SENT)),
            (nothing, None, holds(&SENT), InForce(SENT)),
            (nothing, None, Slot::Empty, Gone(WriteNotConfirmed)),
            (
                nothing,
                Some(&EARLIER),
                holds(&EARLIER),
                EarlierInForce(WriteNotConfirmed),
            ),
            (nothing, Some(&SENT), holds(&SENT), InForce(SENT)),
            // Nobody knows who wrote this one, so it is not the node's.
            (
                nothing,
                None,
                holds(&ROUNDED),
                Gone(ReplacedByAnotherWriter),
            ),
            (None, None, Slot::Empty, Gone(WriteNotConfirmed)),
            (None, None, holds(&SENT), InForce(SENT)),
        ] {
            let known = unseen(answer, earlier);
            let verdict = known.right_after_the_write(&slot);
            assert_eq!(verdict, expected, "{answer:?} {earlier:?} {slot:?}");
        }
        // A number that differs is the device's own only right after the write.
        assert_eq!(
            unseen(accepted, None).later(&holds(&ROUNDED)),
            Gone(ReplacedByAnotherWriter)
        );
    }

    #[test]
    fn a_value_that_is_no_number_is_the_nodes_when_its_bits_are_the_same() {
        let no_number = |bits| Value::Number(f64::from_bits(bits));
        let reported = no_number(0x7FF8_0000_0000_0001);
        let accepted = unseen(Some(&Answered::Accepted), None);
        let slot = Slot::Holds(reported.clone());
        let verdict = accepted.right_after_the_write(&slot);
        assert!(matches!(verdict, Verdict::InForce(_)), "{verdict:?}");
        let known = Known {
            found: Some(&reported),
            ..accepted
        };
        assert!(known.is_ours(&slot));
        assert!(matches!(known.later(&slot), Verdict::InForce(_)));
        let other = Slot::Holds(no_number(0x7FF8_0000_0000_0002));
        assert!(!known.is_ours(&other));
        let replaced = Verdict::Gone(EndCause::ReplacedByAnotherWriter);
        assert_eq!(known.later(&other), replaced);
    }

    #[test]
    fn a_state_that_differs_is_never_taken_for_what_the_device_made_of_it() {
        let on = Value::Boolean(true);
        let known = Known {
            sent: &on,
            ..unseen(Some(&Answered::Accepted), None)
        };
        let off = Slot::Holds(Value::Boolean(false));
        let replaced = Verdict::Gone(EndCause::ReplacedByAnotherWriter);
        assert_eq!(known.right_after_the_write(&off), replaced);
    }

    fn any_value() -> impl Strategy<Value = Value> {
        prop_oneof![
            (0..4_u8).prop_map(|number| Value::Number(number.into())),
            any::<bool>().prop_map(Value::Boolean),
            (0..4_u64).prop_map(Value::Multistate),
        ]
    }

    fn any_slot() -> impl Strategy<Value = Slot> {
        prop_oneof![
            Just(Slot::Empty),
            Just(Slot::Unreadable),
            any_value().prop_map(Slot::Holds),
        ]
    }

    fn any_answer() -> impl Strategy<Value = Option<Answered>> {
        prop_oneof![
            Just(None),
            Just(Some(Answered::Accepted)),
            Just(Some(Answered::Nothing)),
            Just(Some(Answered::Refused(String::new()))),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

        /// A claim is in force only with a value that the node calls its own from then on, and it is never
        /// in force with an empty slot.
        #[test]
        fn what_is_in_force_is_in_the_slot_and_the_nodes_own(
            sent in any_value(),
            found in proptest::option::of(any_value()),
            earlier in [proptest::option::of(any_value()), proptest::option::of(any_value())],
            before in proptest::option::of(any_slot()),
            answer in any_answer(),
            slot in any_slot(),
        ) {
            let known = Known {
                sent: &sent,
                found: found.as_ref(),
                earlier: earlier.each_ref().map(Option::as_ref),
                before: before.as_ref(),
                answer: answer.as_ref(),
            };
            // The node's are the value that was sent, the one that was found in the slot first, and while there
            // is none of those, both values of the claim before.
            let earlier_ones = earlier.iter().flatten().filter(|_| found.is_none());
            let ours = earlier_ones.chain(&found).chain([&sent]);
            let expected = ours.into_iter().any(|one| holds(&slot, one));
            prop_assert_eq!(known.is_ours(&slot), expected);
            match known.later(&slot) {
                Verdict::InForce(value) => {
                    prop_assert_eq!(&slot, &Slot::Holds(value));
                    prop_assert!(known.is_ours(&slot));
                }
                Verdict::EarlierInForce(_) => {
                    prop_assert!(found.is_none());
                    let mut earlier = earlier.iter().flatten();
                    prop_assert!(earlier.any(|one| holds(&slot, one)));
                }
                Verdict::Gone(_) => {
                    prop_assert!(!known.is_ours(&slot));
                }
            }
            // Right after the write one more value can be the node's: a number that was not there before.
            let verdict = known.right_after_the_write(&slot);
            if verdict != known.later(&slot) {
                prop_assert!(!known.was_there(&slot));
                prop_assert_eq!(answer, Some(Answered::Accepted));
                let is_number = matches!(slot, Slot::Holds(Value::Number(_)));
                prop_assert!(is_number);
            }
        }
    }
}
