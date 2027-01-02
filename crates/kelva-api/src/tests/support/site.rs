//! A site with some points and a fault rule on a fan.

use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kelva_base::clock::trust::{Reading, SimulatedTrust};
use kelva_base::clock::{Clock, SimulatedClock};
use kelva_base::id::{EquipmentId, PointId};
use kelva_base::store::Store;
use kelva_base::supervision::{Fence, Heartbeat};
use kelva_faults::event::Evaluated;
use kelva_faults::reader::EventReader;
use kelva_faults::recorder::{Backlog, Now, Recording, Status};
use kelva_points::command::{CommandPath, Commands};
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::sample::{DeviceFlags, Observation, Value, Via};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;
use kelva_runtime::binding::InputBinding;
use kelva_runtime::frame::{Answer, Frame};
use kelva_runtime::instance::Instance;
use kelva_runtime::loader::OrderBook;
use kelva_runtime::losses::Losses;
use kelva_runtime::rule::FaultRule;
use kelva_runtime::sink::{FrameQueue, FrameReceiver, FrameSink, frame_queue};

use super::{last_entry, nowhere, recorder_id, stamps};
use crate::app::{State, WatchedRule};
use crate::{ApiFootprint, COMMANDS_PER_MINUTE, CommandCount};

pub const PERIOD: Duration = Duration::from_secs(5);
pub const RULE: &str = "AHU-0039";

/// The points of the site. A number is also the place in the list: the ids are made from it.
pub const COMMAND: u8 = 1;
pub const STATUS: u8 = 2;
pub const SUPPLY_AIR: u8 = 3;
pub const COUNTER: u8 = 4;
pub const MODE: u8 = 5;
pub const MESSAGE: u8 = 6;
pub const DISABLED: u8 = 7;
/// No point has this one.
pub const NOWHERE: u8 = 99;

pub const FAN_STATUS: &str = "Fan_On_Off_Status__Supply_Fan";

const INPUTS: [(&str, u8); 2] = [
    ("Start_Stop_Command__Supply_Fan", COMMAND),
    (FAN_STATUS, STATUS),
];

pub fn start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

pub fn point(number: u8) -> PointId {
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

pub fn equipment(number: u8) -> EquipmentId {
    EquipmentId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

pub fn records() -> Vec<Point> {
    let named = |number, name, accepts| Point {
        id: point(number),
        name: FieldText::new(name),
        accepts,
        stale_after: PERIOD * 3,
        enabled: number != DISABLED,
    };
    let temperature = Accepts::Number {
        unit: Some(PointUnit {
            unit: Unit::DegreesCelsius,
            scale: Scale::Absolute,
        }),
        unit_is_stated: false,
        range: Some(-40.0..=80.0),
    };
    let plain = Accepts::Number {
        unit: None,
        unit_is_stated: false,
        range: None,
    };
    let state = Accepts::Multistate { range: Some(1..=3) };
    vec![
        named(COMMAND, "Supply fan command", Accepts::Boolean),
        named(STATUS, "Supply fan status", Accepts::Boolean),
        named(SUPPLY_AIR, "Supply air temperature", temperature),
        named(COUNTER, "Starts of the fan", plain),
        named(MODE, "Mode", state),
        named(MESSAGE, "Message", Accepts::Text),
        named(DISABLED, "Spare", Accepts::Boolean),
    ]
}

pub fn rule() -> FaultRule {
    FaultRule::load(open_control_library::bundle(RULE).unwrap()).unwrap()
}

/// An empty folder that is gone when the test ends.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-api-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn file(&self) -> PathBuf {
        self.0.join("node.db")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A site on a clock that stands still until it is moved.
pub struct Site {
    pub clock: SimulatedClock,
    pub intake: Intake,
    pub folder: Folder,
    /// Of every API that this serves.
    pub fence: Fence,
    /// And of every one too.
    pub footprint: ApiFootprint,
    /// No event of this start of the node was there yet when the journal had this number.
    began: u64,
    instance: Instance,
    queue: FrameQueue,
    backlog: Backlog,
    recording: Recording,
    commands: Commands,
    /// Nobody runs it, so every command waits for good. What is commanded for real is a
    /// [`Building`](super::Building).
    _path: CommandPath,
}

impl Site {
    /// Nothing was read yet, and the first frame of the rule is due now.
    pub fn new() -> Self {
        Self::of(records())
    }

    pub fn of(points: Vec<Point>) -> Self {
        let clock = SimulatedClock::starting_at(start());
        let intake = Intake::new(points, clock.clock(), 1).unwrap();
        let folder = Folder::new();
        Self::start(clock, intake, folder)
    }

    /// The same on a file in which event 1 is the last one of the rule on [`equipment`] 2, from an earlier life of the
    /// node. So the first one of this site is event 2.
    pub fn with_the_event_of_another_fan() -> Self {
        let clock = SimulatedClock::starting_at(start());
        let intake = Intake::new(records(), clock.clock(), 1).unwrap();
        let folder = Folder::new();
        let (mut instance, mut queue, _, recording) = watch_the_fan(&clock, &intake, &folder, 2);
        let frame = instance.step(|| read(&clock), &intake.latest_values());
        queue.deliver(frame.unwrap());
        drop(queue);
        assert_eq!(recording.stop().unwrap().unstored, 0);
        Self::start(clock, intake, folder)
    }

    fn start(clock: SimulatedClock, intake: Intake, folder: Folder) -> Self {
        let (instance, queue, backlog, recording) = watch_the_fan(&clock, &intake, &folder, 1);
        let (path, commands) = nowhere::path(&folder, clock.clock());
        Self {
            began: last_entry(&folder),
            clock,
            intake,
            folder,
            fence: Fence::default(),
            footprint: ApiFootprint::default(),
            instance,
            queue,
            backlog,
            recording,
            commands,
            _path: path,
        }
    }

    /// What the node gives to the API.
    pub fn state(&self) -> State {
        State {
            clock: self.clock.clock(),
            points: self.intake.latest_values(),
            events: self.reader(),
            began: self.began,
            rules: vec![WatchedRule {
                rule: RULE.to_owned(),
                equipment: equipment(1),
                monitor: self.recording.monitor(),
            }],
            commands: self.commands.clone(),
            pass: self.fence.pass(),
            boot: nowhere::boot(),
            command_count: CommandCount::new(COMMANDS_PER_MINUTE),
            footprint: self.footprint.clone(),
        }
    }

    pub fn reader(&self) -> EventReader {
        EventReader::open(&self.folder.file()).unwrap()
    }

    /// A sample of a point, now.
    pub fn take(&self, number: u8, value: Value) {
        self.observe(number, Ok(value), None);
    }

    pub fn observe(&self, number: u8, value: Result<Value, FieldText>, flags: Option<DeviceFlags>) {
        let observation = Observation {
            value,
            unit_stated: false,
            flags,
            via: Via::Poll,
            arrived: self.clock.clock().now(),
        };
        self.intake.take(point(number), observation).unwrap();
    }

    /// The frame of the rule that is due now, on these two samples, and then the wait for the next.
    pub fn frame(&mut self, command: bool, status: bool) {
        self.take(COMMAND, Value::Boolean(command));
        self.take(STATUS, Value::Boolean(status));
        self.frame_as_is();
    }

    /// The frame that is due now on whatever the points hold, and then the wait for the next.
    pub fn frame_as_is(&mut self) {
        self.frame_at_once();
        self.clock.advance(PERIOD);
    }

    /// The same without the wait, so that what was read a moment ago is still young.
    fn frame_at_once(&mut self) {
        let frame = self.next_frame();
        let read_at = frame.read_at.civil();
        let is_evaluated = matches!(frame.answer, Answer::Fault | Answer::Clear);
        self.queue.deliver(frame);
        // Until the monitor has taken it in, so that a test sees the same each time.
        wait_until(|| {
            let status = self.status();
            let said_at = match status.now {
                Now::Says { read_at, .. } => Some(read_at),
                Now::Unknown(_) => None,
            };
            let Evaluated { last, not_since } = status.evaluated;
            said_at == Some(read_at)
                && status.events_waiting == 0
                && (if is_evaluated {
                    (last, not_since) == (Some(read_at), None)
                } else {
                    not_since.is_some()
                })
        });
    }

    /// The same while the events cannot be stored. It does not wait for the event.
    pub fn frame_unstored(&mut self) {
        let frame = self.next_frame();
        let read_at = frame.read_at.civil();
        self.queue.deliver(frame);
        wait_until(
            || matches!(self.status().now, Now::Says { read_at: last, .. } if last == read_at),
        );
        self.clock.advance(PERIOD);
    }

    /// The frames of [`until_fault`](Self::until_fault) while the events cannot be stored. Event 4 waits then.
    pub fn until_fault_waits(&mut self) {
        for _ in 0..4 {
            self.take(COMMAND, Value::Boolean(true));
            self.take(STATUS, Value::Boolean(false));
            self.frame_unstored();
        }
        wait_until(|| self.status().events_waiting == 1 && self.status().last_error.is_some());
    }

    /// Keeps every new event from being stored, or ends that.
    pub fn let_storing_fail(&self, fails: bool) {
        let statement = if fails {
            "CREATE TRIGGER fail BEFORE INSERT ON base_journal BEGIN SELECT RAISE(ABORT, 'no'); END"
        } else {
            "DROP TRIGGER fail"
        };
        self.change_by_hand(statement);
    }

    /// Keeps the store from taking the generation of the next recorder, which does not know its session then.
    pub fn refuse_the_next_recorder(&self) {
        // Nobody can raise the highest number there is.
        let statement = "UPDATE base_writer SET generation = ?";
        self.sqlite().execute(statement, [i64::MAX]).unwrap();
    }

    /// Ends that, so that the recorder comes to know its session at its next try.
    pub fn take_the_recorder(&self) {
        self.change_by_hand("UPDATE base_writer SET generation = 9");
    }

    /// Another recorder takes the place of the one that runs, as when that one hangs. The events that wait go on to it.
    pub fn replace_the_recorder(&mut self) {
        self.recording = record(&self.backlog, &self.folder);
    }

    /// How the rule and its recording stand.
    pub fn status(&self) -> Status {
        self.recording.monitor().status()
    }

    fn next_frame(&mut self) -> Frame {
        let latest = self.intake.latest_values();
        let frame = self.instance.step(|| read(&self.clock), &latest);
        frame.unwrap()
    }

    /// A connection to the file of the events, for what the node never does to it.
    pub fn sqlite(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.folder.file()).unwrap()
    }

    /// The frames from the start until the rule is clear, with the fan off. They give 3 events: warming,
    /// restarted and clear.
    pub fn until_clear(&mut self) {
        let last = self.last_entry();
        self.frame_as_is();
        for _ in 0..4 {
            self.frame(false, false);
        }
        self.wait_for_events(last + 3);
    }

    /// Then a fan that does not start, until it is a fault. It gives one event more.
    pub fn until_fault(&mut self) {
        let last = self.last_entry();
        for _ in 0..4 {
            self.frame(true, false);
        }
        self.wait_for_events(last + 1);
    }

    /// The first frames of [`until_fault`](Self::until_fault), after which the next one is the fault.
    pub fn until_almost_fault(&mut self) {
        for _ in 0..3 {
            self.frame(true, false);
        }
    }

    /// And that one, in no time.
    pub fn fault_at_once(&mut self) {
        self.take(COMMAND, Value::Boolean(true));
        self.take(STATUS, Value::Boolean(false));
        self.frame_at_once();
    }

    /// Waits for the disk until the event with this number is stored. It is the last one by then.
    pub fn wait_for_events(&self, number: u64) {
        let reader = self.reader();
        wait_until(|| reader.newest().unwrap() >= number);
        assert_eq!(reader.newest().unwrap(), number);
        wait_until(|| self.status().events_waiting == 0);
    }

    /// Stops the node and starts it again a minute later, on the same file. Every value is gone.
    pub fn restart(self) -> Self {
        let Self {
            clock,
            folder,
            queue,
            recording,
            ..
        } = self;
        drop(queue);
        assert_eq!(recording.stop().unwrap().unstored, 0);
        clock.advance(Duration::from_secs(60));
        let intake = Intake::new(records(), clock.clock(), 2).unwrap();
        Self::start(clock, intake, folder)
    }

    /// Ends what runs the rule, while the API goes on for as long as what this gives is there.
    pub fn end_the_rule(self) -> (SimulatedClock, Intake, Folder, Fence) {
        drop(self.queue);
        assert_eq!(self.recording.stop().unwrap().unstored, 0);
        (self.clock, self.intake, self.folder, self.fence)
    }
}

/// What a frame reads on this clock.
fn read(clock: &SimulatedClock) -> Reading {
    SimulatedTrust::untrusted().trust().read(&clock.clock())
}

fn watch_the_fan(
    clock: &SimulatedClock,
    intake: &Intake,
    folder: &Folder,
    fan: u8,
) -> (Instance, FrameQueue, Backlog, Recording) {
    let rule = rule();
    let (queue, frames) = frame_queue(NonZeroUsize::new(1000).unwrap());
    let backlog = backlog(&rule, equipment(fan), frames, &clock.clock());
    let recording = record(&backlog, folder);
    let bindings = INPUTS.map(|(input, number)| InputBinding::new(input, point(number)));
    let bound = rule.bind(bindings, &intake.latest_values()).unwrap();
    let now = clock.clock().now();
    let book = OrderBook::default();
    let losses = Losses::new(clock.clock());
    let instance = Instance::start(bound, equipment(fan), now, &book, &losses);
    book.work_off();
    // Nobody can choose the offset of an instance, so the clock goes on to its first instant instead. By the time of
    // day it is as before then.
    let wait = instance.next_due().checked_duration_since(now.monotonic());
    clock.advance(wait.unwrap());
    clock.set_civil(now.civil());
    (instance, queue, backlog, recording)
}

/// Begins the next recorder of these events.
fn record(backlog: &Backlog, folder: &Folder) -> Recording {
    let store = Store::open(&folder.file()).unwrap();
    let recorder = backlog.next_turn().open(&store).unwrap();
    let recording = recorder.start(Heartbeat::default()).unwrap();
    recording.begin();
    recording
}

/// What the recorders of this rule on this equipment have.
pub fn backlog(
    rule: &FaultRule,
    equipment: EquipmentId,
    frames: FrameReceiver,
    clock: &Clock,
) -> Backlog {
    let stamps = stamps(clock.clone());
    Backlog::of(
        rule,
        equipment,
        stamps,
        recorder_id(),
        frames,
        clock.clone(),
    )
}

/// Waits for what another thread is about to do, however busy the machine is.
pub fn wait_until(is_so: impl Fn() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "it did not happen"
        );
        thread::sleep(Duration::from_millis(1));
    }
}
