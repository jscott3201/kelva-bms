//! How long a rule was away when the node starts again: asked when the instance is made, and once more at its first
//! frame. Whether it goes on from a saved state then is not decided here, and no state is saved.

use std::time::Duration;

use kelva_base::clock::BootId;
use kelva_base::clock::trust::{Reading, SimulatedTrust};
use kelva_runtime::frame::{Answer, Frame, NotEvaluated};
use kelva_runtime::gap::{Gap, LostTime, Mark, WhyUnknown};

use crate::support::{COMMAND, Fan, HOUR, PERIOD, STATUS, start};

/// How long the thread of a frame is held up: before it copies the inputs, after that and before it reads the clock
/// again, and while the program runs.
type HeldUp = [Duration; 3];

const NOT_HELD_UP: HeldUp = [Duration::ZERO; 3];

/// The node on one machine: the rule, and what says whether its clock is trusted.
struct Node {
    fan: Fan,
    trust: SimulatedTrust,
    boot: BootId,
}

/// A frame, and the two readings of the clock that it took: before it copied its inputs, and after that.
struct Ran {
    frame: Frame,
    earliest: Reading,
    latest: Reading,
}

impl Node {
    fn new() -> Self {
        Self::on(Fan::new(), "one")
    }

    fn on(fan: Fan, boot: &str) -> Self {
        Self {
            fan,
            trust: SimulatedTrust::trusted(),
            boot: BootId::new(boot).unwrap(),
        }
    }

    /// The machine is off for this long, and then the node is ready to run.
    fn after_a_reboot(self, off: Duration) -> Self {
        let ready = self.fan.now().civil() + off;
        Self::on(Fan::ready_at(ready), "two")
    }

    fn read(&self) -> Reading {
        self.trust.trust().read(&self.fan.clock.clock())
    }

    /// The frame that is due now, on new samples.
    fn frame(&mut self, held_up: HeldUp) -> Ran {
        self.fan.take(COMMAND, true);
        self.fan.take(STATUS, true);
        self.frame_as_is(held_up)
    }

    /// The same on what the table holds. The readings are those that the frame itself takes.
    fn frame_as_is(&mut self, held_up: HeldUp) -> Ran {
        let [before_the_copy, after_the_copy, in_the_program] = held_up;
        let (clock, trust) = (self.fan.clock.clone(), self.trust.trust());
        let mut readings = Vec::new();
        let now = || {
            let is_first = readings.is_empty();
            if !is_first {
                clock.advance(after_the_copy);
            }
            let reading = trust.read(&clock.clock());
            readings.push(reading);
            clock.advance(if is_first {
                before_the_copy
            } else {
                in_the_program
            });
            reading.moment
        };
        let frame = self.fan.instance.step(now, &self.fan.latest).unwrap();
        let [earliest, latest] = readings[..] else {
            panic!(
                "a frame reads the clock twice, not {} times",
                readings.len()
            );
        };
        Ran {
            frame,
            earliest,
            latest,
        }
    }

    /// The mark of `ran`, when the engine accepted it.
    fn mark(&self, ran: &Ran) -> Option<Mark> {
        let is_accepted = matches!(
            ran.frame.answer,
            Answer::Fault | Answer::Clear | Answer::NotEvaluated(NotEvaluated::Restarted)
        );
        is_accepted.then(|| Mark::of(&self.boot, ran.earliest))
    }

    /// The gap from `mark` to the frame that the instance would run next, as whoever has the instance asks for it.
    fn gap_since(&self, mark: &Mark) -> Gap {
        let next_due = self.fan.instance.next_due();
        mark.gap_until(next_due, &self.boot, self.read(), LostTime::NOTHING)
    }

    fn until_the_next_frame(&self) -> Duration {
        let now = self.fan.now().monotonic();
        let next_due = self.fan.instance.next_due();
        next_due.checked_duration_since(now).unwrap()
    }
}

/// The program starts again 2 s after its last frame. The instants of its frames are where they were, so no slot is
/// missed when it is ready in time, and one more for each frame that an input holds.
#[test]
fn after_a_restart_of_the_program_the_gap_is_a_whole_number_of_periods_and_grows_until_a_frame_runs()
 {
    let mut node = Node::new();
    node.fan.until_clear();
    let last = node.frame(NOT_HELD_UP);
    let mark = node.mark(&last).unwrap();
    node.fan.clock.advance(Duration::from_secs(2));
    // The time of day is of no use here, and is not needed.
    node.trust = SimulatedTrust::untrusted();
    node.fan.clock.set_civil(start() - HOUR);

    node.fan.starts_again();
    assert_eq!(node.gap_since(&mark), Gap::Known(PERIOD));
    // The frame of the first instant is held, because no input was read since the start.
    node.fan.clock.advance(PERIOD - Duration::from_secs(2));
    assert_eq!(node.gap_since(&mark), Gap::Known(PERIOD));
    let held = node.frame_as_is(NOT_HELD_UP);
    assert_eq!(node.mark(&held), None);
    assert_eq!(node.gap_since(&mark), Gap::Known(2 * PERIOD));
    // The next one runs, a quarter of a period late. It is asked again right before that.
    node.fan.clock.advance(PERIOD + PERIOD / 4);
    assert_eq!(node.gap_since(&mark), Gap::Known(2 * PERIOD + PERIOD / 4));
    let first = node.frame(NOT_HELD_UP);
    assert!(node.mark(&first).is_some());
}

/// Its boot clock begins again, and with it the instants of the frames. The machine is ready 20 s after its last frame.
#[test]
fn after_a_reboot_the_gap_runs_to_the_first_instant_of_the_new_boot_and_only_by_a_trusted_clock() {
    let mut node = Node::new();
    node.fan.until_clear();
    let last = node.frame(NOT_HELD_UP);
    let mark = node.mark(&last).unwrap();

    let node = node.after_a_reboot(Duration::from_secs(20));
    let until_due = node.until_the_next_frame();
    assert!(until_due > Duration::ZERO && until_due < PERIOD);
    let gap = Gap::Known(Duration::from_secs(20) + until_due);
    assert_eq!(node.gap_since(&mark), gap);
    node.fan.clock.advance(until_due);
    assert_eq!(node.gap_since(&mark), gap);

    // Somebody sets the clock back before the first frame.
    let too_early = last.earliest.moment.civil() - Duration::from_secs(3);
    node.fan.clock.set_civil(too_early);
    let earlier = Gap::Unknown(WhyUnknown::ClockReadsEarlier);
    assert_eq!(node.gap_since(&mark), earlier);
}

/// The last frame is held up, and so is the first one after the start. The rows have the milliseconds. A frame is on time
/// for a quarter of a period, which is 1.25 s. All the time since the first look of the last frame has to be in the gap.
#[test]
fn a_thread_that_is_held_up_while_it_copies_never_makes_the_gap_shorter() {
    let down = Duration::from_millis(700);
    for (held_up, is_on_time) in [
        ([0, 1200, 0], true),
        ([0, 12_000, 0], false),
        ([1200, 0, 0], true),
        ([12_000, 0, 0], false),
        ([0, 0, 1200], true),
        ([0, 0, 12_000], true),
        ([400, 800, 12_000], true),
        ([1000, 2000, 300], false),
    ] {
        for is_rebooted in [false, true] {
            let case = format!("{held_up:?}, rebooted: {is_rebooted}");
            let held_up = held_up.map(Duration::from_millis);
            let [before_the_copy, after_the_copy, _] = held_up;
            let until_read = before_the_copy + after_the_copy;

            let mut node = Node::new();
            node.fan.until_clear();
            let last = node.frame(held_up);
            assert_eq!(last.frame.late_by(), until_read, "{case}");
            assert_eq!(last.frame.late_by() <= PERIOD / 4, is_on_time, "{case}");
            let mark = node.mark(&last).unwrap();

            if is_rebooted {
                node = node.after_a_reboot(down);
            } else {
                node.fan.clock.advance(down);
                node.fan.starts_again();
            }
            let until_due = node.until_the_next_frame();
            let away = held_up.iter().sum::<Duration>() + down + until_due;
            assert_eq!(node.gap_since(&mark), Gap::Known(away), "{case}, at load");

            node.fan.clock.advance(until_due);
            let first = node.frame(held_up);
            assert!(node.mark(&first).is_some(), "{case}");
            let (due, now) = (first.frame.due, first.latest);
            let gap = mark.gap_until(due, &node.boot, now, LostTime::NOTHING);
            assert_eq!(
                gap,
                Gap::Known(away + until_read),
                "{case}, at the first frame"
            );
        }
    }
}
