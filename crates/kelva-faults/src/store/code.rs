//! The words that stand in the table for the cases of a type.
//!
//! They are part of the format. A case without a word does not compile, and a word that is not in the list
//! is refused when it is read.

use kelva_points::table::Quality;
use kelva_runtime::frame::{HoldCause, RunStart};

/// A type whose cases have a word each.
pub(super) trait Code: Sized + 'static {
    /// Every case.
    #[cfg(test)]
    const ALL: &'static [Self];

    fn code(&self) -> &'static str;

    /// `None` for a word that no case has.
    fn from_code(code: &str) -> Option<Self>;
}

macro_rules! codes {
    ($type:ty { $($code:literal = ($($case:tt)+),)+ }) => {
        impl Code for $type {
            #[cfg(test)]
            const ALL: &'static [Self] = &[$($($case)+),+];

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
    "inputs_back" = (RunStart::InputsBack),
    "frame_missed" = (RunStart::FrameMissed),
    "frame_late" = (RunStart::FrameLate),
    "clock_step" = (RunStart::ClockStep),
    "input_gap" = (RunStart::InputGap),
    "panicked" = (RunStart::Panicked),
    "not_continuous" = (RunStart::NotContinuous),
});
