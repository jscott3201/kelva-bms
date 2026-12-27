//! What a test makes go wrong with a program. No program of the library does any of it.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::fmt;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use oce_api::{Engine, OcError};

use crate::continuity::WentBack;

/// What a thread dies of in a test. Whoever learns of that drops it, and that panics as well.
pub(crate) struct DiesAgain;

impl Drop for DiesAgain {
    fn drop(&mut self) {
        panic!("a test wanted this panic, in what the first one carried");
    }
}

/// Later than any frame of a test, in seconds of its run.
pub(crate) const LONG_AFTER: f64 = 1.0e9;

/// Where an instance works with its program, or somebody tells of a loss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// Where its engine is made, on the loader or on the scan thread. There is none yet.
    Make,
    /// Where the outputs of an engine that was just made are compared with the program's.
    Compare,
    /// Between the copy of the inputs and the look at what was lost.
    Copy,
    /// In the gate, at the first input.
    Gate,
    /// Where the engine's cadence says where a frame lies in its run.
    Time,
    /// Where a tracker is made for a new engine.
    Tracker,
    /// Where the trackers judge a frame, in the run that was there before it.
    Judge,
    /// The same in a run that begins in the frame.
    JudgeTheFirst,
    /// In the engine, once the frame has begun.
    Frame,
    /// Where the state of its engine is captured.
    Capture,
    /// Where a state goes into an engine that was just made.
    Restore,
    /// Where an engine is dropped.
    Drop,
    /// Where a loss is written into a list of its own, before any lock that a frame takes.
    Write,
    /// Where the loss gets its time, just before the clock is read.
    Clock,
    /// Where it has its time, just before the frames can hear of it.
    Swap,
}

type Act = Box<dyn FnOnce() + Send>;

#[derive(Default)]
pub(crate) struct Faults(Mutex<Planned>);

#[derive(Default)]
struct Planned {
    /// One panic each, at the next time that its place is met, once the place was passed this many times.
    panics: Vec<(Place, u32)>,
    /// What happens once, beside the program, when its place is met.
    acts: Vec<(Place, Act)>,
    /// Where time goes back, once each.
    steps: Vec<(Place, WentBack)>,
    /// How many engines are refused from now on.
    refusals: u32,
    /// Whoever makes the next engine waits here until the other end is gone.
    hangs: Option<(Sender<()>, Receiver<()>)>,
    /// The thread of each engine that anybody began to make.
    makers: Vec<Option<String>>,
}

impl fmt::Debug for Faults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Faults")
    }
}

/// A thread that stops at a place, and goes on when this is dropped.
pub(crate) struct Stopped {
    arrived: Receiver<()>,
    _goes_on: Sender<()>,
}

impl Stopped {
    /// Waits until a thread stands there. When none comes the test fails and does not hang.
    pub(crate) fn wait(&self) {
        self.arrived.recv_timeout(Duration::from_secs(10)).unwrap();
    }
}

/// An engine that is being made and does not get done until this is dropped.
pub(crate) struct Hanging {
    began: Receiver<()>,
    _goes_on: Sender<()>,
}

impl Hanging {
    /// Waits until somebody hangs, and fails when nobody does in half a minute.
    pub(crate) fn until_it_hangs(&self) {
        self.began.recv_timeout(Duration::from_secs(30)).unwrap();
    }
}

impl Faults {
    fn planned(&self) -> std::sync::MutexGuard<'_, Planned> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Makes these places panic, each of them once, the next time that they are met. A place that is named twice panics
    /// twice.
    pub(crate) fn panic_at(&self, places: &[Place]) {
        let panics = places.iter().map(|place| (*place, 0));
        self.planned().panics.extend(panics);
    }

    /// Lets this place pass once, and makes it panic when it is met again.
    pub(crate) fn panic_at_the_second(&self, place: Place) {
        self.planned().panics.push((place, 1));
    }

    /// Lets this happen, once, when the place is met the next time.
    pub(crate) fn act_at(&self, place: Place, act: impl FnOnce() + Send + 'static) {
        self.planned().acts.push((place, Box::new(act)));
    }

    /// Makes time go back in this way, once, where the trackers judge the next frame.
    pub(crate) fn go_back_at(&self, place: Place, how: WentBack) {
        self.planned().steps.push((place, how));
    }

    /// Whether a test wants time to go back here.
    pub(crate) fn goes_back(&self, place: Place) -> Option<WentBack> {
        self.meet(place);
        let mut planned = self.planned();
        let at = planned.steps.iter().position(|(it, _)| *it == place);
        at.map(|at| planned.steps.remove(at).1)
    }

    /// Stops whoever comes to this place next, until what this gives is dropped.
    pub(crate) fn stop_at(&self, place: Place) -> Stopped {
        let ((arrives, arrived), (goes_on, until)) = (channel(), channel::<()>());
        self.act_at(place, move || {
            // Both end with an error when the test has let go.
            let _ = arrives.send(());
            let _ = until.recv();
        });
        Stopped {
            arrived,
            _goes_on: goes_on,
        }
    }

    /// Nothing that is planned and has not come yet comes any more.
    pub(crate) fn forget(&self) {
        *self.planned() = Planned::default();
    }

    /// How many of the panics have not come yet.
    pub(crate) fn panics_left(&self) -> usize {
        self.planned().panics.len()
    }

    /// The name of the thread that made each engine, or began to. The thread of a test has the name of the test, and a
    /// scan thread its own.
    pub(crate) fn makers(&self) -> Vec<String> {
        let makers = self.planned().makers.clone();
        makers.into_iter().map(Option::unwrap).collect()
    }

    /// Makes the engine refuse to be made this many times.
    pub(crate) fn refuse_engines(&self, times: u32) {
        self.planned().refusals = times;
    }

    /// Makes the next one who makes an engine hang.
    pub(crate) fn hang(&self) -> Hanging {
        let ((begins, began), (goes_on, until)) = (channel(), channel());
        self.planned().hangs = Some((begins, until));
        Hanging {
            began,
            _goes_on: goes_on,
        }
    }

    /// Panics, hangs or does something else when a test wants that here.
    pub(crate) fn meet(&self, place: Place) {
        let mut planned = self.planned();
        if place == Place::Make {
            let maker = thread::current().name().map(str::to_owned);
            planned.makers.push(maker);
        }
        let at = planned.panics.iter().position(|(it, _)| *it == place);
        let panics = at.is_some_and(|at| {
            let passes = &mut planned.panics[at].1;
            let is_passed = *passes > 0;
            *passes = passes.saturating_sub(1);
            if !is_passed {
                planned.panics.remove(at);
            }
            !is_passed
        });
        let hangs = (place == Place::Make).then(|| planned.hangs.take());
        let act = planned.acts.iter().position(|(it, _)| *it == place);
        let act = act.map(|at| planned.acts.remove(at).1);
        drop(planned);
        if let Some(act) = act {
            act();
        }
        if let Some(Some((begins, until))) = hangs {
            begins.send(()).unwrap();
            // It ends with an error, when the test lets go.
            let _ = until.recv();
        }
        assert!(!panics, "a test wanted this panic, at {place:?}");
    }

    /// The engine's own refusal of a program that is no program, when a test wants one here.
    pub(crate) fn refuse(&self) -> Result<(), OcError> {
        let mut planned = self.planned();
        if planned.refusals == 0 {
            return Ok(());
        }
        planned.refusals -= 1;
        Engine::new().load_cxf(b"").map(drop)
    }
}
