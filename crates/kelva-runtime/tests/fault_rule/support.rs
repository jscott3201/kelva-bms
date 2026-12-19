//! A fan with a command and a status, and the rule that watches it, on a simulated clock.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::{Moment, SimulatedClock};
use kelva_base::id::PointId;
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::{DeviceFlags, Observation, Value, Via};
use kelva_points::table::{Intake, LatestValues};
use kelva_points::text::FieldText;
use kelva_runtime::binding::InputBinding;
use kelva_runtime::frame::{Answer, Frame, HeldInput, HoldCause, NotEvaluated, NotRunning};
use kelva_runtime::instance::Instance;
use kelva_runtime::rule::FaultRule;

pub const PERIOD: Duration = Duration::from_secs(5);

/// Both points are stale after three missed polls.
pub const STALE_AFTER: Duration = Duration::from_secs(15);

pub const COMMAND: &str = "Start_Stop_Command__Supply_Fan";
pub const STATUS: &str = "Fan_On_Off_Status__Supply_Fan";

pub const CLEAR: Answer = Answer::Clear;
pub const RESTARTED: Answer = Answer::NotEvaluated(NotEvaluated::Restarted);

pub struct Fan {
    pub clock: SimulatedClock,
    pub intake: Intake,
    pub latest: LatestValues,
    pub instance: Instance,
}

impl Fan {
    /// The rule with nothing but the defaults. Its first frame is due now.
    pub fn new() -> Self {
        Self::with_status_bound(|binding| binding)
    }

    /// The rule with the binding of the status changed.
    pub fn with_status_bound(change: impl Fn(InputBinding) -> InputBinding) -> Self {
        let clock = SimulatedClock::starting_at(start());
        let points = [COMMAND, STATUS].map(|input| Point {
            id: point(input),
            name: FieldText::new(input),
            accepts: Accepts::Boolean,
            stale_after: STALE_AFTER,
            enabled: true,
        });
        let intake = Intake::new(points, clock.clock(), 1).unwrap();
        let latest = intake.latest_values();
        let bindings = [
            InputBinding::new(COMMAND, point(COMMAND)),
            change(InputBinding::new(STATUS, point(STATUS))),
        ];
        let bound = rule().bind(bindings, &latest).unwrap();
        let instance = Instance::start(bound, clock.clock().now());
        Self {
            clock,
            intake,
            latest,
            instance,
        }
    }

    pub fn now(&self) -> Moment {
        self.clock.clock().now()
    }

    /// The device answered for the point of `input`, now.
    pub fn answer(&self, input: &str, value: Result<Value, FieldText>, flags: Option<DeviceFlags>) {
        let observation = Observation {
            value,
            flags,
            via: Via::Poll,
            arrived: self.now(),
        };
        self.intake.take(point(input), observation).unwrap();
    }

    /// A good sample of `input` from a device that says nothing about it.
    pub fn take(&self, input: &str, on: bool) {
        self.answer(input, Ok(Value::Boolean(on)), None);
    }

    pub fn set_enabled(&self, input: &str, enabled: bool) {
        self.intake.set_enabled(point(input), enabled).unwrap();
    }

    /// The frame that is due now, if one is.
    pub fn step(&mut self) -> Option<Frame> {
        self.instance.step(self.now(), &self.latest)
    }

    /// New samples of both points and the frame that is due now, and then the wait for the next.
    pub fn frame(&mut self, command: bool, status: bool) -> Frame {
        self.take(COMMAND, command);
        self.take(STATUS, status);
        self.frame_as_is()
    }

    /// The frame that is due now on what the table holds, and then the wait for the next.
    pub fn frame_as_is(&mut self) -> Frame {
        let frame = self.step().unwrap();
        self.clock.advance(PERIOD);
        frame
    }

    /// The answers of this many frames on the same command and status.
    pub fn answers(&mut self, frames: usize, command: bool, status: bool) -> Vec<Answer> {
        (0..frames)
            .map(|_| self.frame(command, status).answer)
            .collect()
    }

    /// Runs on agreement from a fresh state until the answer is clear.
    pub fn until_clear(&mut self) {
        let answers = self.answers(4, true, true);
        assert_eq!(answers, [RESTARTED, RESTARTED, RESTARTED, Answer::Clear]);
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

/// The answer of a frame that `input` held.
pub fn held(input: &str, cause: HoldCause) -> Answer {
    Answer::NotEvaluated(NotEvaluated::InputHeld(HeldInput {
        input: input.into(),
        cause,
    }))
}

/// The answer of a frame that still waits for `input`.
pub fn warming(input: &str, cause: HoldCause, overdue: bool) -> Answer {
    let waiting_for = HeldInput {
        input: input.into(),
        cause,
    };
    Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Warming {
        waiting_for,
        overdue,
    }))
}

/// Whether the output is on. Fails when the program did not run.
pub fn is_on(frame: &Frame, output: &str) -> bool {
    match frame.output(output) {
        Some(Value::Boolean(on)) => *on,
        other => panic!("{output} is {other:?} in {frame:?}"),
    }
}
