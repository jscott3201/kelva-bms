//! A fan with a command and a status and the rule that watches it, AHU-0039, on a simulated clock; and a
//! folder for a file. The unit tests and the tests in `tests/recording` share it.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]
#![allow(dead_code, reason = "neither of the two uses all of it")]

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, Clock, SimulatedClock};
use kelva_base::id::{EquipmentId, PointId, ServiceId};
use kelva_base::journal::Stamps;
use kelva_base::store::Store;
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::{DeviceFlags, Observation, Value, Via};
use kelva_points::table::{Intake, LatestValues};
use kelva_points::text::FieldText;
use kelva_runtime::binding::InputBinding;
use kelva_runtime::frame::{Answer, Frame, HeldInput, HoldCause, NotEvaluated, NotRunning};
use kelva_runtime::instance::Instance;
use kelva_runtime::loader::OrderBook;
use kelva_runtime::losses::Losses;
use kelva_runtime::rule::FaultRule;

pub const PERIOD: Duration = Duration::from_secs(5);

pub const COMMAND: &str = "Start_Stop_Command__Supply_Fan";
pub const STATUS: &str = "Fan_On_Off_Status__Supply_Fan";

pub const RESTARTED: Answer = Answer::NotEvaluated(NotEvaluated::Restarted);

/// Room for every frame of a test.
pub const ROOM: NonZeroUsize = NonZeroUsize::new(5000).unwrap();

pub struct Fan {
    pub clock: SimulatedClock,
    pub intake: Intake,
    pub latest: LatestValues,
    pub instance: Instance,
}

impl Fan {
    /// The rule on a fan of which nothing was read yet. Its first frame is due now.
    pub fn new() -> Self {
        let clock = SimulatedClock::starting_at(start());
        let points = [COMMAND, STATUS].map(|input| Point {
            id: point(input),
            name: FieldText::new(input),
            accepts: Accepts::Boolean,
            stale_after: PERIOD * 3,
            enabled: true,
        });
        let intake = Intake::new(points, clock.clock(), 1).unwrap();
        let latest = intake.latest_values();
        let bindings = [COMMAND, STATUS].map(|input| InputBinding::new(input, point(input)));
        let bound = rule().bind(bindings, &latest).unwrap();
        let now = clock.clock().now();
        let book = OrderBook::default();
        let losses = Losses::new(clock.clock());
        let instance = Instance::start(bound, equipment(1), now, &book, &losses);
        book.work_off();
        // Nobody can choose the offset of an instance, so the clock goes on to its first instant instead, where it
        // is `start` by the time of day.
        let wait = instance.next_due().checked_duration_since(now.monotonic());
        clock.advance(wait.unwrap());
        clock.set_civil(start());
        Self {
            clock,
            intake,
            latest,
            instance,
        }
    }

    pub fn clock(&self) -> Clock {
        self.clock.clock()
    }

    /// A sample of `input`, now.
    pub fn take(&self, input: &str, on: bool, flags: Option<DeviceFlags>) {
        let observation = Observation {
            value: Ok(Value::Boolean(on)),
            unit_stated: false,
            flags,
            via: Via::Poll,
            arrived: self.clock().now(),
        };
        self.intake.take(point(input), observation).unwrap();
    }

    /// New samples of both points and the frame that is due now, and then the wait for the next.
    pub fn frame(&mut self, command: bool, status: bool) -> Frame {
        self.take(STATUS, status, None);
        self.frame_with_status_as_is(command)
    }

    /// A new sample of the command, and whatever the table holds of the status.
    pub fn frame_with_status_as_is(&mut self, command: bool) -> Frame {
        self.take(COMMAND, command, None);
        self.frame_as_is()
    }

    /// The frame that is due now on what the table holds, and then the wait for the next.
    pub fn frame_as_is(&mut self) -> Frame {
        let frame = self.step();
        self.clock.advance(PERIOD);
        frame.unwrap()
    }

    /// The frame that is due now, if one is.
    pub fn step(&mut self) -> Option<Frame> {
        let trust = SimulatedTrust::untrusted().trust();
        let reading = || trust.read(&self.clock.clock());
        self.instance.step(reading, &self.latest)
    }

    pub fn frames(&mut self, count: usize, command: bool, status: bool) -> Vec<Frame> {
        (0..count).map(|_| self.frame(command, status)).collect()
    }

    /// The frames in which a rule that has just started, and that nothing was read for, gets to clear, with
    /// the fan off.
    pub fn until_clear(&mut self) -> Vec<Frame> {
        let mut frames = vec![self.frame_as_is()];
        frames.extend(self.frames(4, false, false));
        assert_eq!(frames.last().unwrap().answer, Answer::Clear);
        frames
    }

    /// A fan that does not start, until it is a fault, and then does: the frames of a rule from its start.
    pub fn trip_and_clear(&mut self) -> Vec<Frame> {
        let mut frames = self.until_clear();
        frames.extend(self.frames(5, true, false));
        assert_eq!(frames.last().unwrap().answer, Answer::Fault);
        frames.extend(self.frames(5, true, true));
        assert_eq!(frames.last().unwrap().answer, Answer::Clear);
        frames
    }
}

pub fn start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

pub fn rule() -> FaultRule {
    FaultRule::load(open_control_library::bundle("AHU-0039").unwrap()).unwrap()
}

/// The point that feeds `input`.
pub fn point(input: &str) -> PointId {
    let number = if input == COMMAND { 1 } else { 2 };
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

pub fn equipment(number: u8) -> EquipmentId {
    EquipmentId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The stamps of the third start of a node on `clock`, which nobody trusts.
pub fn stamps(clock: Clock) -> Stamps {
    let trust = SimulatedTrust::untrusted().trust();
    Stamps::new(clock, trust, BootId::new("boot-1").unwrap(), Some(3)).unwrap()
}

/// The id that the site has for its recorder.
pub fn recorder_id() -> ServiceId {
    ServiceId::mint(UNIX_EPOCH, [7; 10]).unwrap()
}

pub fn held(input: &str, cause: HoldCause) -> Answer {
    Answer::NotEvaluated(NotEvaluated::InputHeld(HeldInput {
        input: input.into(),
        cause,
    }))
}

pub fn warming(input: &str, cause: HoldCause) -> Answer {
    Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Warming {
        waiting_for: HeldInput {
            input: input.into(),
            cause,
        },
        overdue: false,
    }))
}

/// An empty folder that is gone when the test ends.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-faults-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn file(&self) -> PathBuf {
        self.0.join("node.db")
    }

    pub fn store(&self) -> Store {
        Store::open(&self.file()).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
