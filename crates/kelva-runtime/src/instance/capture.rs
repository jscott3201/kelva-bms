//! What an instance leaves for the next start of the node, after its last frame.

use std::error::Error;
use std::fmt;
use std::time::Duration;

use kelva_base::clock::trust::Reading;
use kelva_base::clock::{Moment, MonotonicTime};
use kelva_base::store::MOST_BYTES;
use kelva_points::sample::Arrival;
use tracing::error;

use super::Instance;
use super::running::Running;
use crate::binding::BoundInput;
use crate::boundary::contain;
use crate::gap::Mark;
use crate::snapshot::{InstanceName, LastFrame, Snapshot, ThisStart};
#[cfg(test)]
use crate::tests::faults::Place;

impl Instance {
    /// Captures the state after the last frame, for the start of the node that comes after `start`. It is for an orderly
    /// stop, when no frame comes any more, and for the thread that ran the frames.
    ///
    /// Only an instance whose run would go on at its next frame has a state that is of any use. The others give the reason
    /// why there is none, and start fresh the next time.
    ///
    /// `now` reads the clock of the frames. It is called once, when the state is there. When it shows that the time of day
    /// was set back since the last frame, the snapshot does not trust the time of that frame.
    ///
    /// # Errors
    ///
    /// [`NotCaptured`]. A panic in the work for this instance is one of the reasons, and one in `now` leaves this.
    pub fn capture(
        &self,
        start: &ThisStart,
        now: impl FnOnce() -> Moment,
    ) -> Result<Snapshot, NotCaptured> {
        let last = contain(|| self.last_state()).unwrap_or(Err(NotCaptured::Panicked))?;
        let last_frame = LastFrame {
            mark: Mark::saved_at(&start.boot, last.looked, now()),
            silence_left: last.silence_left,
        };
        let snapshot = Snapshot::of(&last.name, start, last.frame, &last_frame, last.state);
        match snapshot.bytes() {
            ..=MOST_BYTES => Ok(snapshot),
            bytes => Err(NotCaptured::TooLong(bytes)),
        }
    }

    /// The same for a scan thread, which has other instances to capture after this one. So a panic in `now` costs this capture
    /// and no other. The log says why there is none, when that is out of the ordinary.
    pub(crate) fn captured(
        &self,
        start: &ThisStart,
        now: impl FnOnce() -> Moment,
    ) -> Option<Snapshot> {
        let captured = contain(|| self.capture(start, now));
        let captured = captured.unwrap_or(Err(NotCaptured::Panicked));
        if let Err(why) = &captured
            && !why.is_ordinary()
        {
            let (rule, equipment) = (&self.rule.id, self.equipment);
            error!(rule, %equipment, %why, "the state of a fault rule was not captured for the next start");
        }
        captured.ok()
    }

    fn last_state(&self) -> Result<LastState, NotCaptured> {
        let Running {
            engine,
            first,
            is_late,
            run,
            ..
        } = &self.program;
        let made = engine.as_ref().ok_or(NotCaptured::NotRunning)?;
        let last = made.engine.accepted.ok_or(NotCaptured::NoFrame)?;
        // The engine has refused every frame since, and the next one would not follow the one that it accepted.
        if self.last_seen != Some(last.instant) {
            return Err(NotCaptured::NotRunning);
        }
        if *is_late {
            return Err(NotCaptured::LastFrameLate);
        }
        if self.listener.has_more_to_hear() {
            return Err(NotCaptured::LossToHear);
        }
        #[cfg(test)]
        self.rule.program.faults.meet(Place::Capture);
        let state = made.engine.state_snapshot();
        let state = state.map_err(|error| NotCaptured::EngineRefused(error.to_string()))?;
        Ok(LastState {
            name: InstanceName::with(&self.rule, self.equipment, run.offset),
            frame: (last.instant - first, last.engine_time),
            looked: last.looked,
            silence_left: silence_left(
                &self.rule.inputs,
                &self.readings,
                last.looked.moment.monotonic(),
            ),
            state: state.into_bytes(),
        })
    }
}

/// The state after the last frame.
struct LastState {
    name: InstanceName,
    /// The number of the frame in its run, and the time that the program was told.
    frame: (u64, Duration),
    /// The first reading of the clock that the frame took.
    looked: Reading,
    /// See [`LastFrame::silence_left`].
    silence_left: Option<Duration>,
    /// The engine's bytes.
    state: Vec<u8>,
}

/// How long the inputs may be silent from the last frame on: the least, over those with a [check of their
/// own](crate::continuity::longest_silence), of the age limit less the age of the reading that the frame used. `None` when
/// no input has such a check.
///
/// `readings` are those of the frame, and `looked` is its first reading of the clock. The [gap](crate::gap) of the next
/// start runs from the same moment, so the age and the gap together are the silence. A reading that came after it has no
/// age yet.
///
/// The gate lets no reading pass that is older than the limit. If one is, or if there is none, something is wrong. Nothing
/// is left then, and the next start is a fresh one.
fn silence_left(
    inputs: &[BoundInput],
    readings: &[Option<Arrival>],
    looked: MonotonicTime,
) -> Option<Duration> {
    let watched =
        { inputs.iter().enumerate() }.filter(|(_, input)| input.longest_silence.is_some());
    let left = watched.map(|(at, input)| {
        let reading = readings.get(at).and_then(Option::as_ref);
        let left = reading.map(|reading| {
            let age = looked.checked_duration_since(reading.received);
            input.age_limit.saturating_sub(age.unwrap_or_default())
        });
        left.unwrap_or_default()
    });
    left.min()
}

/// Why an instance leaves no snapshot. It starts fresh the next time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotCaptured {
    /// There is no run that would go on: it waits for its engine or its inputs, its last frame was held or refused, or it
    /// is parked.
    NotRunning,
    /// Its engine has accepted no frame in this start.
    NoFrame,
    /// Its last frame was a late one, and the next starts fresh in any case.
    LastFrameLate,
    /// A [loss](crate::losses) was told since the last frame, and the next one would start fresh for it.
    LossToHear,
    /// It would take this many bytes, and a change of the store holds fewer.
    TooLong(usize),
    /// The engine gives no state, for this reason.
    EngineRefused(String),
    /// There was a panic. Its text is in the log.
    Panicked,
}

impl NotCaptured {
    /// Whether nobody has to know of it: the next frame would not have gone on from the last one either.
    pub(super) const fn is_ordinary(&self) -> bool {
        match self {
            Self::NotRunning | Self::NoFrame | Self::LastFrameLate | Self::LossToHear => true,
            Self::TooLong(_) | Self::EngineRefused(_) | Self::Panicked => false,
        }
    }
}

impl fmt::Display for NotCaptured {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => f.write_str("it has no run that would go on"),
            Self::NoFrame => f.write_str("it has had no frame in this start"),
            Self::LastFrameLate => f.write_str("its last frame was late"),
            Self::LossToHear => f.write_str("time or readings were lost since its last frame"),
            Self::TooLong(bytes) => write!(f, "{bytes} bytes are too many to store at once"),
            Self::EngineRefused(why) => write!(f, "the engine gives no state: {why}"),
            Self::Panicked => f.write_str("it panicked"),
        }
    }
}

impl Error for NotCaptured {}
