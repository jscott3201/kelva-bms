//! The look at the clock after the last frames, before the states are captured. It is made on the thread of the test, so the
//! test sees what the thread logs.

use super::*;
use crate::snapshot::tests::start;
use crate::tests::log_lines::Log;

#[test]
fn a_look_that_fails_costs_every_rule_of_the_thread_its_state_and_the_log_counts_them() {
    let mut thread = Simulated::new();
    for name in ["a", "b", "c"] {
        thread.add(name, 5, |_| 0);
    }
    let Simulated { table, worker, .. } = thread;
    let worker = worker.work(|wait| {
        table.clock.advance(wait);
        match table.now().monotonic().since_origin().as_secs() {
            11.. => Heard::Stop,
            _ => Heard::Nothing,
        }
    });
    let captures = Captures::of(start(7));
    let says = "WARN nobody could look at the clock after the last frames of a scan thread, \
                so its fault rules start fresh the next time rules=3";
    let fails: fn() -> bool = || false;
    let looks = [
        (fails, 0, vec![says]),
        (|| panic!("this look panics"), 0, vec![says]),
        (|| true, 3, vec![]),
    ];
    for (number, (look, captured, lines)) in looks.into_iter().enumerate() {
        let log = Log::new();
        worker.capture(look, &captures);
        assert_eq!(captures.all().len(), captured, "{number}");
        assert_eq!(log.lines(), lines, "{number}");
    }
}
