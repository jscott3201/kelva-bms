//! The words that stand in the table for the cases of a type.
//!
//! They are part of the format. A case without a word does not compile, and a word that is not in the list
//! is refused when it is read.

use kelva_points::table::Quality;
use kelva_runtime::continuity::{Break, Reason};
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
    "frame_missed" = (RunStart::NotContinuous(Reason::Missed)),
    "frame_late" = (RunStart::NotContinuous(Reason::Unplaced)),
    "clock_step" = (RunStart::NotContinuous(Reason::Pending(Break::ClockStep))),
    // No tracker gives this one: a frame that is continuous ends no run.
    "not_continuous" = (RunStart::NotContinuous(Reason::Continuous)),
});
