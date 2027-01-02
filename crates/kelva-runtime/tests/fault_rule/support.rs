//! A fan with a command and a status, and the rule that watches it, on a simulated clock.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::trust::{Reading, SimulatedTrust};
use kelva_base::clock::{Moment, SimulatedClock};
use kelva_base::id::{EquipmentId, PointId};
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

/// Both points are stale after three missed polls.
pub const STALE_AFTER: Duration = Duration::from_secs(15);

pub const HOUR: Duration = Duration::from_secs(3600);

/// The step of the times in the random traces. In seconds every multiple of it is an exact number, so that a silence of
/// just the longest length is one in the model and in the engine.
pub const TICK: Duration = Duration::from_micros(15_625);

/// How many steps of [`TICK`] a frame may run after its instant and be on time.
pub const ON_TIME: u32 = 80;

pub const COMMAND: &str = "Start_Stop_Command__Supply_Fan";
pub const STATUS: &str = "Fan_On_Off_Status__Supply_Fan";

pub const CLEAR: Answer = Answer::Clear;
pub const RESTARTED: Answer = Answer::NotEvaluated(NotEvaluated::Restarted);

pub struct Fan {
    pub clock: SimulatedClock,
    pub intake: Intake,
    pub latest: LatestValues,
    pub losses: Losses,
    pub instance: Instance,
}

impl Fan {
    /// The rule with nothing but the defaults. Its first frame is due now.
    pub fn new() -> Self {
        Self::with_status_bound(|binding| binding)
    }

    /// The rule with the binding of the status changed.
    pub fn with_status_bound(change: impl Fn(InputBinding) -> InputBinding) -> Self {
        Self::with([STALE_AFTER; 2], change)
    }

    /// The rule on points that go stale after this long: that of the command, and that of the status.
    pub fn with_stale_after(stale_after: [Duration; 2]) -> Self {
        Self::with(stale_after, |binding| binding)
    }

    /// The rule on a machine that starts at `civil`. Its first frame is due less than a period later.
    pub fn ready_at(civil: SystemTime) -> Self {
        let clock = SimulatedClock::starting_at(civil);
        Self::started(clock, [STALE_AFTER; 2], |binding| binding)
    }

    /// The program starts again on the same machine. It has read no input yet.
    pub fn starts_again(&mut self) {
        *self = Self::started(self.clock.clone(), [STALE_AFTER; 2], |binding| binding);
    }

    fn with(stale_after: [Duration; 2], change: impl Fn(InputBinding) -> InputBinding) -> Self {
        let clock = SimulatedClock::starting_at(start());
        let fan = Self::started(clock, stale_after, change);
        until_the_first_frame(&fan.clock, &fan.instance);
        fan
    }

    fn started(
        clock: SimulatedClock,
        stale_after: [Duration; 2],
        change: impl Fn(InputBinding) -> InputBinding,
    ) -> Self {
        let points = [COMMAND, STATUS].into_iter().zip(stale_after);
        let points = points.map(|(input, stale_after)| Point {
            id: point(input),
            name: FieldText::new(input),
            accepts: Accepts::Boolean,
            stale_after,
            enabled: true,
        });
        let intake = Intake::new(points, clock.clock(), 1).unwrap();
        let latest = intake.latest_values();
        let bindings = [
            InputBinding::new(COMMAND, point(COMMAND)),
            change(InputBinding::new(STATUS, point(STATUS))),
        ];
        let bound = rule().bind(bindings, &latest).unwrap();
        let book = OrderBook::default();
        let losses = Losses::new(clock.clock());
        let instance = Instance::start(bound, equipment(), clock.clock().now(), &book, &losses);
        book.work_off();
        Self {
            clock,
            intake,
            latest,
            losses,
            instance,
        }
    }

    pub fn now(&self) -> Moment {
        self.clock.clock().now()
    }

    /// The device answered for the point of `input`, now.
    pub fn answer(&self, input: &str, value: Result<Value, FieldText>, flags: Option<DeviceFlags>) {
        answer_at(self.now(), &self.intake, input, value, flags);
    }

    /// A good sample of `input` from a device that says nothing about it.
    pub fn take(&self, input: &str, on: bool) {
        self.answer(input, Ok(Value::Boolean(on)), None);
    }

    /// The time of day is set right after a time that the boot clock did not count, as when a machine was paused.
    pub fn lose(&self, time: Duration) {
        let before = self.now();
        self.clock.set_civil(before.civil() + time);
        self.losses.clock_stepped(before, self.now());
    }

    pub fn lose_an_hour(&self) {
        self.lose(HOUR);
    }

    pub fn set_enabled(&self, input: &str, enabled: bool) {
        self.intake.set_enabled(point(input), enabled).unwrap();
    }

    /// The frame that is due now, if one is.
    pub fn step(&mut self) -> Option<Frame> {
        self.instance.step(|| read(&self.clock), &self.latest)
    }

    /// The frame that is due now, on a thread that is held up for this long between its look at the clock
    /// and its copy of the inputs. The new samples come at the end of that.
    pub fn step_held_up(&mut self, held_up: Duration, command: bool, status: bool) -> Frame {
        let looked_at = read(&self.clock);
        let mut readings = 0;
        let now = || {
            readings += 1;
            if readings > 1 {
                return read(&self.clock);
            }
            self.clock.advance(held_up);
            let arrived = self.clock.clock().now();
            for (input, on) in [(COMMAND, command), (STATUS, status)] {
                answer_at(arrived, &self.intake, input, Ok(Value::Boolean(on)), None);
            }
            looked_at
        };
        self.instance.step(now, &self.latest).unwrap()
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

/// What a frame reads on this clock.
fn read(clock: &SimulatedClock) -> Reading {
    SimulatedTrust::untrusted().trust().read(&clock.clock())
}

/// Nobody can choose the offset of an instance, so the clock goes on to its first instant instead, where it is
/// [`start`] by the time of day.
fn until_the_first_frame(clock: &SimulatedClock, instance: &Instance) {
    let now = clock.clock().now().monotonic();
    clock.advance(instance.next_due().checked_duration_since(now).unwrap());
    clock.set_civil(start());
}

pub fn answer_at(
    arrived: Moment,
    intake: &Intake,
    input: &str,
    value: Result<Value, FieldText>,
    flags: Option<DeviceFlags>,
) {
    let observation = Observation {
        value,
        unit_stated: false,
        flags,
        via: Via::Poll,
        arrived,
    };
    intake.take(point(input), observation).unwrap();
}

pub fn start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

pub fn rule() -> FaultRule {
    FaultRule::load(open_control_library::bundle("AHU-0039").unwrap()).unwrap()
}

pub fn equipment() -> EquipmentId {
    EquipmentId::mint(UNIX_EPOCH, [1; 10]).unwrap()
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
