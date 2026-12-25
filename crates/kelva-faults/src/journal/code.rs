//! The words that stand in an entry for the cases of a type.
//!
//! They are part of the format. A case without a word does not compile, and a word that is not in the list
//! is refused when it is read.

use std::borrow::Cow;

use kelva_points::table::Quality;
use kelva_runtime::frame::{HoldCause, RunStart};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::event::StoredStateCode;

/// A type whose cases have a word each.
pub(crate) trait Code: Copy + 'static {
    /// Every case.
    const ALL: &'static [Self];

    /// One with the longest word.
    fn longest() -> Self;

    fn code(&self) -> &'static str;

    /// `None` for a word that no case has.
    fn from_code(code: &str) -> Option<Self>;
}

macro_rules! codes {
    ($type:ty { $($code:literal = ($($case:tt)+),)+ }) => {
        impl Code for $type {
            const ALL: &'static [Self] = &[$($($case)+),+];

            fn longest() -> Self {
                let [first, ..] = [$($($case)+),+];
                Self::ALL.iter().fold(first, |longest, case| {
                    if case.code().len() > longest.code().len() { *case } else { longest }
                })
            }

            fn code(&self) -> &'static str {
                match *self {
                    $($($case)+ => $code,)+
                }
            }

            fn from_code(code: &str) -> Option<Self> {
                match code {
                    $($code => Some($($case)+),)+
                    _ => None,
                }
            }
        }
    };
}

/// A case that is written and read as its word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Word<T>(pub(super) T);

impl<T: Code> Serialize for Word<T> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(self.0.code())
    }
}

impl<'de, T: Code> Deserialize<'de> for Word<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let code = Cow::<str>::deserialize(from)?;
        let case = T::from_code(&code).ok_or_else(|| D::Error::custom("a word of no case"))?;
        Ok(Self(case))
    }
}

#[cfg(test)]
impl<T: Code> schemars::JsonSchema for Word<T> {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        std::any::type_name::<T>().into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let words: Vec<_> = T::ALL.iter().map(Code::code).collect();
        schemars::json_schema!({ "type": "string", "enum": words })
    }
}

/// What a rule said of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    Fault,
    Clear,
    NotEvaluated,
}

/// Why it said nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reason {
    NotRunning,
    InputHeld,
    EngineRefused,
    Restarted,
}

/// Why the program did not run. The last five are why the rule is parked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Halt {
    Loading,
    Warming,
    UnableToStart,
    ClockOutOfRange,
    Panicked,
    EngineNotBuilt,
    EngineBuildStalled,
    ProgramUnreadable,
}

codes!(Said {
    "fault" = (Said::Fault),
    "clear" = (Said::Clear),
    "not_evaluated" = (Said::NotEvaluated),
});

codes!(Reason {
    "not_running" = (Reason::NotRunning),
    "input_held" = (Reason::InputHeld),
    "engine_refused" = (Reason::EngineRefused),
    "restarted" = (Reason::Restarted),
});

codes!(Halt {
    "loading" = (Halt::Loading),
    "warming" = (Halt::Warming),
    "unable_to_start" = (Halt::UnableToStart),
    "clock_out_of_range" = (Halt::ClockOutOfRange),
    "panicked" = (Halt::Panicked),
    "engine_not_built" = (Halt::EngineNotBuilt),
    "engine_build_stalled" = (Halt::EngineBuildStalled),
    "program_unreadable" = (Halt::ProgramUnreadable),
});

codes!(Quality {
    "ok" = (Quality::Ok),
    "stale" = (Quality::Stale),
    "bad" = (Quality::Bad),
    "down" = (Quality::Down),
    "disabled" = (Quality::Disabled),
    "never_read" = (Quality::NeverRead),
});

codes!(HoldCause {
    "no_such_point" = (HoldCause::NoSuchPoint),
    "disabled" = (HoldCause::Disabled),
    "down" = (HoldCause::Down),
    "never_read" = (HoldCause::NeverRead),
    "stale" = (HoldCause::Stale),
    "bad" = (HoldCause::Bad),
    "too_old" = (HoldCause::TooOld),
    "device_fault" = (HoldCause::DeviceFault),
    "out_of_service" = (HoldCause::OutOfService),
    "wrong_kind" = (HoldCause::WrongKind),
    "wrong_unit" = (HoldCause::WrongUnit),
    "not_finite" = (HoldCause::NotFinite),
    "out_of_range" = (HoldCause::OutOfRange),
});

codes!(RunStart {
    "load" = (RunStart::Load),
    "restored" = (RunStart::Restored),
    "inputs_back" = (RunStart::InputsBack),
    "frame_missed" = (RunStart::FrameMissed),
    "frame_late" = (RunStart::FrameLate),
    "clock_step" = (RunStart::ClockStep),
    "input_gap" = (RunStart::InputGap),
    "panicked" = (RunStart::Panicked),
    "not_continuous" = (RunStart::NotContinuous),
});

codes!(StoredStateCode {
    "restored" = (StoredStateCode::Restored),
    "class_starts_fresh" = (StoredStateCode::ClassStartsFresh),
    "no_snapshot" = (StoredStateCode::NoSnapshot),
    "damaged" = (StoredStateCode::Damaged),
    "not_the_last_stop" = (StoredStateCode::NotTheLastStop),
    "other_engine_version" = (StoredStateCode::OtherEngineVersion),
    "other_instance" = (StoredStateCode::OtherInstance),
    "refused_by_engine" = (StoredStateCode::RefusedByEngine),
    "gap_unknown" = (StoredStateCode::GapUnknown),
    "gap_too_long" = (StoredStateCode::GapTooLong),
});
