//! A claim: one write from its request to its end.

use std::borrow::Cow;

use kelva_base::clock::{BootId, MonotonicTime};
use kelva_base::redacted::Personal;
use kelva_points::command::{
    Claim, ClaimState, EndCause, Level, Outcome, Refusal, Sent, Slot, Writer,
};
use kelva_points::point::PointUnit;
use kelva_points::sample::Value;
use kelva_points::text::FieldText;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::point::ValueAnswer;
use super::{UntrustedText, Utc, millis};
use crate::problem::{sentence, with_short_numbers, words};

/// Types that are written as the ledger spells them.
macro_rules! spelled {
    ($($(#[$doc:meta])+ $name:ident($case:ident), $schema:literal, $description:literal;)+) => {$(
        $(#[$doc])+
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) struct $name(pub(crate) $case);

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.0.code())
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                $schema.into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                let codes = $case::ALL.map(|case| case.code());
                json_schema!({"description": $description, "type": "string", "enum": codes})
            }
        }
    )+};
}

spelled! {
    /// Whether a request that writes went out.
    SentName(Sent), "Sent",
        "Whether a request that writes went out to a device. `unknown` is not `no`: it may have.";
    /// A level of command authority.
    LevelName(Level), "Level",
        "The level that a write is made at, the strongest first. Only `operator` can be written yet.";
    /// The rule that refused a write.
    RuleName(Refusal), "Refusal", "The rule that refused a write. Nothing was sent that writes.";
    /// Why a claim ended.
    CauseName(EndCause), "EndCause",
        "Why a claim ended, or why its write failed. `replaced` is by a later claim of this node.";
}

impl<'de> Deserialize<'de> for LevelName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let code = String::deserialize(deserializer)?;
        let level = Level::from_code(&code);
        level
            .map(Self)
            .ok_or_else(|| D::Error::custom("no level has this name"))
    }
}

/// One write that somebody asked for. The node keeps every one, also one that was refused.
///
/// `outcome` says what came of the write. `state` says how the claim stands now: a write that was applied may be
/// over since.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Claim")]
pub(crate) struct ClaimAnswer {
    /// The id of the claim. Read it or release it by this.
    pub(crate) id: String,
    /// The id of the point.
    point: String,
    level: LevelName,
    /// The value that was asked for.
    value: ValueAnswer,
    by: WriterAnswer,
    /// Why, in the words of whoever asked.
    reason: UntrustedText,
    /// When the node took the request.
    made_at: Utc,
    outcome: OutcomeAnswer,
    state: StateAnswer,
    sent_to_device: SentName,
    /// What the device reported in the slot of the claim after the write. It may make another number of the one
    /// that it was sent. Null when nothing was read after the write.
    read_back: Option<SlotAnswer>,
    /// The priority of the slot on the device, from 1 to 16. 1 is the strongest. Null when the request was refused
    /// before that was settled.
    #[schemars(range(min = 1, max = 16))]
    priority: Option<u8>,
    /// When it ends by itself. Null when the request was refused before that was settled.
    ends: Option<EndsAnswer>,
    /// The id of the claim that it took the place of.
    replaces: Option<String>,
    /// Who or what ended it. Null until that is decided. The claim may still be over for another cause, when
    /// somebody else has taken the slot by then.
    ending: Option<EndingAnswer>,
    /// When it was over: its slot was read without its value, and nothing that was sent for it can still land.
    over_at: Option<Utc>,
    /// Whether the disk has the claim as it is here. While the disk takes nothing or is slow a claim ends all the same,
    /// and this is false until that is stored. A restart before that can forget a release: read the claim after it, and
    /// release it again if it has not ended.
    is_recorded: bool,
}

/// Who asked for something.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Writer")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum WriterAnswer {
    /// A person, by the name that came with the request. There is no sign-in yet, so nobody has checked it.
    PersonAsNamed {
        #[serde(serialize_with = "raw")]
        #[schemars(with = "UntrustedText")]
        name: Personal<UntrustedText>,
    },
}

/// What came of a write. It says no more than was read back from the device, and stays as it is once it is known.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Outcome")]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum OutcomeAnswer {
    /// Nobody knows yet. The claim counts as in force until its slot was read and says otherwise.
    Unknown,
    /// The value was read in its slot, and no stronger slot was in use.
    Applied,
    /// The value was read in its slot, and a stronger slot decided what the point did.
    Shadowed {
        /// The priority of the strongest slot in use. It was in control.
        #[schemars(range(min = 1, max = 16))]
        by_priority: u8,
    },
    /// Nothing that writes was sent.
    Refused {
        rule: RuleName,
        /// Why, for a person.
        detail: String,
    },
    /// Something was sent or may have been, and the value is not in force.
    Failed {
        cause: CauseName,
        /// Why, for a person.
        detail: String,
    },
}

/// How a claim stands now.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "ClaimState")]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum StateAnswer {
    /// The device is being asked, and nothing is known yet.
    Pending,
    /// The value was read in its slot, and no stronger slot is in use.
    Applied,
    /// The value was read in its slot, and a stronger slot decides what the point does.
    Shadowed {
        /// The priority of the strongest slot in use. It is in control.
        #[schemars(range(min = 1, max = 16))]
        by_priority: u8,
    },
    /// Nobody knows what the slot holds. It is read as soon as the device answers, if that is on loopback. Until then
    /// the claim counts as in force.
    Unconfirmed,
    /// Its end is decided, and the node brings it about. Its slot was not seen without its value yet, or something
    /// that was sent for it may still land.
    Ending {
        /// Whether this has lasted for a day. A person should look at the device. The node goes on if that is on
        /// loopback.
        is_abandoned: bool,
    },
    /// It is over.
    Over { cause: CauseName },
    /// It was refused, and never was in force.
    Refused,
}

/// What one slot of a device held.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Slot")]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum SlotAnswer {
    Empty,
    Holds {
        value: ValueAnswer,
    },
    /// Something that is no value of the point.
    Unreadable,
}

/// When a claim ends by itself. A clock decides it that no change of the time of day moves.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Ends")]
pub(crate) struct EndsAnswer {
    /// How long it lasts from `made_at`, in milliseconds.
    after_ms: u64,
    /// How much of that is left, in milliseconds. 0 once it is to end. Null for a claim that was never in force, and
    /// when nobody can tell because the machine has started anew.
    left_ms: Option<u64>,
    /// The end as a time. Null when the clock of the machine was not trusted at `made_at`: go by `left_ms` then.
    at: Option<Utc>,
}

/// Who or what ended a claim.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Ending")]
pub(crate) struct EndingAnswer {
    cause: CauseName,
    at: Utc,
    /// Who decided it. Null when the node did.
    by: Option<WriterAnswer>,
    /// Why, in their words, if they said.
    reason: Option<UntrustedText>,
}

impl ClaimAnswer {
    /// How `claim` stands at `now`, which belongs to this run of the boot clock.
    pub(crate) fn new(claim: &Claim, boot: &BootId, now: MonotonicTime) -> Self {
        let left = claim.time_left(boot, now).filter(|_| !is_refused(claim));
        Self {
            id: claim.id.to_string(),
            point: claim.point.to_string(),
            level: LevelName(claim.level),
            value: ValueAnswer::new(&claim.value, claim.unit),
            by: (&claim.writer).into(),
            reason: recorded(&claim.reason),
            made_at: Utc(claim.made.at),
            outcome: (&claim.outcome).into(),
            state: claim.state.into(),
            sent_to_device: SentName(claim.write.sent),
            read_back: (claim.write.after.as_ref()).map(|slot| SlotAnswer::new(slot, claim.unit)),
            priority: claim.hold.as_ref().map(|hold| hold.slot),
            ends: claim.hold.as_ref().map(|hold| EndsAnswer {
                after_ms: millis(hold.length),
                left_ms: left.map(millis),
                at: hold.ends_at.map(Utc),
            }),
            replaces: claim.replaces.as_ref().map(ToString::to_string),
            ending: claim.ending.as_ref().map(|ending| EndingAnswer {
                cause: CauseName(ending.cause),
                at: Utc(ending.at),
                by: ending.by.as_ref().map(WriterAnswer::from),
                reason: ending.reason.as_ref().map(recorded),
            }),
            over_at: claim.over_at.map(Utc),
            is_recorded: claim.is_recorded,
        }
    }
}

fn is_refused(claim: &Claim) -> bool {
    claim.state == ClaimState::Refused
}

/// The ledger keeps no mark of a cut.
fn recorded(text: &FieldText) -> UntrustedText {
    UntrustedText::recorded(text.as_str())
}

impl SlotAnswer {
    fn new(slot: &Slot, unit: Option<PointUnit>) -> Self {
        match slot {
            Slot::Empty => Self::Empty,
            // A device may report a number that is none, which JSON cannot write.
            Slot::Holds(Value::Number(number)) if !number.is_finite() => Self::Unreadable,
            // The ledger writes to no device that has the point in another unit.
            Slot::Holds(value) => Self::Holds {
                value: ValueAnswer::new(value, unit),
            },
            Slot::Unreadable => Self::Unreadable,
        }
    }
}

/// Writes a name into an answer, which is to have it.
fn raw<S: Serializer>(name: &Personal<UntrustedText>, serializer: S) -> Result<S::Ok, S::Error> {
    name.reveal_personal().serialize(serializer)
}

impl From<&Writer> for WriterAnswer {
    fn from(writer: &Writer) -> Self {
        // The ledger knows no other kind yet. One that it gets needs a case of its own here.
        Self::PersonAsNamed {
            name: Personal::new(UntrustedText::recorded(writer.name().reveal_personal())),
        }
    }
}

impl From<&Outcome> for OutcomeAnswer {
    fn from(outcome: &Outcome) -> Self {
        match outcome {
            Outcome::Unknown => Self::Unknown,
            Outcome::Applied => Self::Applied,
            Outcome::Shadowed { by } => Self::Shadowed { by_priority: *by },
            Outcome::Refused(why) => Self::Refused {
                rule: RuleName(why.rule),
                detail: match why.rule {
                    // The ledger may name a wait here, which counts from the first answer. This is read at any time.
                    Refusal::EarlierClaimOpen => {
                        "An earlier claim on the point had not ended then.".to_owned()
                    }
                    _ => sentence(words(why)),
                },
            },
            Outcome::Failed(why) => Self::Failed {
                cause: CauseName(why.cause),
                detail: sentence(with_short_numbers(&why.text)),
            },
        }
    }
}

impl From<ClaimState> for StateAnswer {
    fn from(state: ClaimState) -> Self {
        match state {
            ClaimState::Pending => Self::Pending,
            ClaimState::Applied => Self::Applied,
            ClaimState::Shadowed { by } => Self::Shadowed { by_priority: by },
            ClaimState::Unconfirmed => Self::Unconfirmed,
            ClaimState::Ending { is_abandoned } => Self::Ending { is_abandoned },
            ClaimState::Over(cause) => Self::Over {
                cause: CauseName(cause),
            },
            ClaimState::Refused => Self::Refused,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_number_that_is_none_in_a_slot_is_told_as_unreadable() {
        let shown = |number| SlotAnswer::new(&Slot::Holds(Value::Number(number)), None);
        for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let slot = serde_json::to_value(shown(number)).unwrap_or_default();
            assert_eq!(slot, json!({"is": "unreadable"}));
        }
        let slot = serde_json::to_value(shown(21.0)).unwrap_or_default();
        let value = json!({"kind": "number", "number": 21.0, "unit": null});
        assert_eq!(slot, json!({"is": "holds", "value": value}));
    }
}
