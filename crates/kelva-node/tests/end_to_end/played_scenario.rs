//! The simulated device plays its own failure to start, and the node finds it.
//!
//! The node does not see the fan, only what it read of it last, and it judges that only in the frames of its rule. So two
//! waits come before the delay of the rule: from the command to the next read, and from that read to the next frame. Each
//! is nothing at best, and a whole poll interval or a whole period at worst. Nobody at a site chooses them, so each test
//! here plays the scenario at one end of both. The worst is a command right after a read, and a read right after a frame:
//! the fault is said latest there.
//!
//! The first wait decides with the length of the failure in how many frames the node sees it, and so whether the rule says
//! the fault at all. The second only decides when it says it. But a fault that it says after the fan has proved is of no use
//! to whoever watches the scenario, so these tests want it before that.
//!
//! [`failure_outlasts_delay`](crate::failure_outlasts_delay) compares the durations alone.

use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

use kelva_bench_device::scenario::{
    END, FAN_COMMANDED_AT, FAN_PROVES_AT, supply_fan_fails_to_start,
};
use kelva_faults::recorder::Now;
use kelva_runtime::frame::Answer;
use tokio::time::sleep;

use crate::building::Building;
use crate::failure_outlasts_delay::delay;

/// How far a read is from the frame that it is right beside, and how far the command is from the read that it is right
/// beside. No two of the three fall on one instant, where real time would say which comes first. So the two differ, and
/// each is some steps of the building's clocks.
const READ_BESIDE_FRAME: Duration = Duration::from_millis(200);
const COMMAND_BESIDE_READ: Duration = Duration::from_millis(400);

/// How often a test looks at what the node did. A read and a frame each stand until the next one, which is seconds away.
const LOOK: Duration = Duration::from_millis(500);

/// Where in its turn something happens that the node then waits for the next turn to see.
#[derive(Clone, Copy, Debug)]
enum Comes {
    /// Right after a turn, so the wait for the next one is the longest.
    RightAfter,
    /// Right before the next turn, so the wait for it is the shortest.
    RightBefore,
}

impl Comes {
    /// How long after a turn that is, when there is one in each `interval` and `near` is how far apart the two are.
    fn after_a_turn(self, near: Duration, interval: Duration) -> Duration {
        match self {
            Self::RightAfter => near,
            Self::RightBefore => interval - near,
        }
    }

    /// Fails the test unless a `wait` for the next turn is as long as this says, to the steps of the clocks.
    fn is_shown_by(self, wait: Duration, near: Duration, interval: Duration) {
        let expected = interval - self.after_a_turn(near, interval);
        assert!(
            wait.abs_diff(expected) < near / 2,
            "{self:?}: a wait of {wait:?} and not of {expected:?}"
        );
    }
}

/// What the node did while the scenario played.
#[derive(Debug, Default)]
struct Seen {
    /// When the device answered a read.
    reads: Vec<SystemTime>,
    /// When each frame was, and what the rule said in it.
    frames: Vec<(SystemTime, Answer)>,
}

/// When the device last answered a read of the node.
fn last_read(building: &Building) -> SystemTime {
    let device = &building.health().network.devices[0];
    device.last_answer.expect("the device has answered").civil()
}

/// Notes what the node does for as long as the scenario plays.
async fn watch(building: &Building, end: SystemTime) -> Seen {
    let mut seen = Seen::default();
    while building.clock.clock().now().civil() < end {
        building.clock_is_kept();
        let read = last_read(building);
        if seen.reads.last() != Some(&read) {
            seen.reads.push(read);
        }
        let now = building.health().rule.now;
        let Now::Says {
            answer, read_at, ..
        } = now
        else {
            panic!("the rule says nothing: {now:?}");
        };
        if seen.frames.last().is_none_or(|(last, _)| *last != read_at) {
            seen.frames.push((read_at, answer));
        }
        sleep(LOOK).await;
    }
    seen
}

/// Plays the scenario to a node whose reads and frames lie as the two say: the command against the reads of the device, and
/// those against the frames of the rule. The rule has to say the fault while the fan fails to prove, no sooner than its
/// delay allows, and go on with it until the fan proves.
async fn the_fault_is_found(command: Comes, read: Comes) {
    let mut building = Building::new().await;
    let unused = SocketAddr::from(([127, 0, 0, 1], 0));
    let configured = building.configuration(unused);
    let interval = configured.site().network().limits.poll_interval;
    let period = Duration::from_secs(configured.site().rule().period().seconds());
    assert_eq!(
        interval, period,
        "the reads move against the frames, so a test holds its place between the two for one turn only"
    );
    let delay = delay(configured.site().rule());

    // The node reads the device first when it starts, and a building without a node is at a frame.
    building
        .clock
        .advance(read.after_a_turn(READ_BESIDE_FRAME, period));
    building.start_between_frames("first").await;
    building.until_the_first_frame().await;
    let is_clear = |answer: &Answer| *answer == Answer::Clear;
    building.until_it_says("clear", is_clear).await;

    let now = building.clock.clock().now().civil();
    let mut commanded = last_read(&building) + command.after_a_turn(COMMAND_BESIDE_READ, interval);
    while commanded < now + FAN_COMMANDED_AT {
        commanded += interval;
    }
    let start = commanded - FAN_COMMANDED_AT;
    sleep(start.duration_since(now).unwrap()).await;
    let (played, seen) = tokio::join!(
        supply_fan_fails_to_start(&building.device),
        watch(&building, start + END)
    );
    played.unwrap();

    // The waits were those that the test is about.
    let next_read = seen.reads.iter().find(|at| **at > commanded).unwrap();
    let frames = || seen.frames.iter();
    let (next_frame, _) = frames().find(|(at, _)| at > next_read).unwrap();
    let wait = next_read.duration_since(commanded).unwrap();
    command.is_shown_by(wait, COMMAND_BESIDE_READ, interval);
    let wait = next_frame.duration_since(*next_read).unwrap();
    read.is_shown_by(wait, READ_BESIDE_FRAME, period);

    let mut said: Vec<_> = frames().collect();
    said.dedup_by(|(_, answer), (_, before)| answer == before);
    let [
        (_, Answer::Clear),
        (found, Answer::Fault),
        (cleared, Answer::Clear),
    ] = said[..]
    else {
        panic!("not clear, a fault and clear again: {seen:#?}");
    };
    let proves = start + FAN_PROVES_AT;
    assert!(
        commanded + delay <= *found && *found < proves && proves < *cleared,
        "commanded at {commanded:?}, with a delay of {delay:?}, proves at {proves:?}: {seen:#?}"
    );

    let stopped = building.stop().await;
    assert!(stopped.is_in_order(), "{stopped:#?}");
}

/// The worst: both waits are the longest.
#[tokio::test(start_paused = true)]
async fn the_fault_is_found_when_the_fan_is_commanded_after_a_read_and_that_comes_after_a_frame() {
    the_fault_is_found(Comes::RightAfter, Comes::RightAfter).await;
}

#[tokio::test(start_paused = true)]
async fn the_fault_is_found_when_the_fan_is_commanded_after_a_read_and_that_comes_before_a_frame() {
    the_fault_is_found(Comes::RightAfter, Comes::RightBefore).await;
}

#[tokio::test(start_paused = true)]
async fn the_fault_is_found_when_the_fan_is_commanded_before_a_read_and_that_comes_after_a_frame() {
    the_fault_is_found(Comes::RightBefore, Comes::RightAfter).await;
}

/// The best: both waits are the shortest.
#[tokio::test(start_paused = true)]
async fn the_fault_is_found_when_the_fan_is_commanded_before_a_read_and_that_comes_before_a_frame()
{
    the_fault_is_found(Comes::RightBefore, Comes::RightBefore).await;
}
