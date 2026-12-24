//! How long a rule was away when the node starts again: asked when the instance is made, and once more at its first
//! frame. Whether it goes on from a saved state then is not decided here, and no state is saved.

use std::time::Duration;

use kelva_base::clock::BootId;
use kelva_base::clock::trust::{Reading, SimulatedTrust};
use kelva_runtime::frame::{Answer, NotEvaluated};
use kelva_runtime::gap::{Gap, LostTime, Mark, WhyUnknown};

use crate::support::{COMMAND, Fan, HOUR, PERIOD, STATUS, start};

/// The node on one machine: the rule, and what says whether its clock is trusted.
struct Node {
    fan: Fan,
    trust: SimulatedTrust,
    boot: BootId,
}

impl Node {
    fn new() -> Self {
        Self {
            fan: Fan::new(),
            trust: SimulatedTrust::trusted(),
            boot: BootId::new("one").unwrap(),
        }
    }

    fn read(&self) -> Reading {
        self.trust.trust().read(&self.fan.clock.clock())
    }

    /// The frame that is due now, on new samples, and its mark when the engine accepted it.
    fn frame(&mut self) -> Option<Mark> {
        self.fan.take(COMMAND, true);
        self.fan.take(STATUS, true);
        self.frame_as_is()
    }

    /// The same on what the table holds.
    fn frame_as_is(&mut self) -> Option<Mark> {
        let read_at = self.read();
        let frame = self.fan.step().unwrap();
        assert_eq!(frame.read_at, read_at.moment);
        let is_accepted = matches!(
            frame.answer,
            Answer::Fault | Answer::Clear | Answer::NotEvaluated(NotEvaluated::Restarted)
        );
        is_accepted.then(|| Mark::of(&self.boot, read_at))
    }

    /// The gap from `mark` to the frame that the instance would run next, as whoever has the instance asks for it.
    fn gap_since(&self, mark: &Mark) -> Gap {
        let next_due = self.fan.instance.next_due();
        mark.gap_until(next_due, &self.boot, self.read(), LostTime::default())
    }
}

/// The program starts again 2 s after its last frame. The instants of its frames are where they were, so no slot is
/// missed when it is ready in time, and one more for each frame that an input holds.
#[test]
fn after_a_restart_of_the_program_the_gap_is_a_whole_number_of_periods_and_grows_until_a_frame_runs()
 {
    let mut node = Node::new();
    node.fan.until_clear();
    let mark = node.frame().unwrap();
    node.fan.clock.advance(Duration::from_secs(2));
    // The time of day is of no use here, and is not needed.
    node.trust = SimulatedTrust::untrusted();
    node.fan.clock.set_civil(start() - HOUR);

    node.fan.starts_again();
    assert_eq!(node.gap_since(&mark), Gap::Known(PERIOD));
    // The frame of the first instant is held, because no input was read since the start.
    node.fan.clock.advance(PERIOD - Duration::from_secs(2));
    assert_eq!(node.gap_since(&mark), Gap::Known(PERIOD));
    assert_eq!(node.frame_as_is(), None);
    assert_eq!(node.gap_since(&mark), Gap::Known(2 * PERIOD));
    // The next one runs, a quarter of a period late. It is asked again right before that.
    node.fan.clock.advance(PERIOD + PERIOD / 4);
    assert_eq!(node.gap_since(&mark), Gap::Known(2 * PERIOD + PERIOD / 4));
    assert!(node.frame().is_some());
}

/// Its boot clock begins again, and with it the instants of the frames. The machine is ready 20 s after its last frame.
#[test]
fn after_a_reboot_the_gap_runs_to_the_first_instant_of_the_new_boot_and_only_by_a_trusted_clock() {
    let mut node = Node::new();
    node.fan.until_clear();
    let last = node.read();
    let mark = node.frame().unwrap();

    let ready = last.moment.civil() + Duration::from_secs(20);
    let node = Node {
        fan: Fan::ready_at(ready),
        trust: SimulatedTrust::trusted(),
        boot: BootId::new("two").unwrap(),
    };
    let now = node.read().moment.monotonic();
    let until_due = node.fan.instance.next_due().checked_duration_since(now);
    let until_due = until_due.unwrap();
    assert!(until_due > Duration::ZERO && until_due < PERIOD);
    let gap = Gap::Known(Duration::from_secs(20) + until_due);
    assert_eq!(node.gap_since(&mark), gap);
    node.fan.clock.advance(until_due);
    assert_eq!(node.gap_since(&mark), gap);

    // Somebody sets the clock back before the first frame.
    node.fan
        .clock
        .set_civil(last.moment.civil() - Duration::from_secs(3));
    let earlier = Gap::Unknown(WhyUnknown::ClockReadsEarlier);
    assert_eq!(node.gap_since(&mark), earlier);
}
