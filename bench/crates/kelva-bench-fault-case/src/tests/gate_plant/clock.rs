//! When a case can run: on the steps of the plant, from a midnight on, and without a change of the clock.

use super::{Run, file, place, refusal, rows, with};

/// Each row: the start, the zone, the warm-up, the length and the step of a case, and what stands in the reason. A dash is a
/// case that runs.
///
/// In Chicago the clocks go forward on 14 March 2027 at 02:00 and back on 7 November, and in St. John's they went forward
/// on 2 April 2000 one minute after midnight. In Recife they went forward on 8 October 2000 and back on the 15th, so the first
/// and the last second of that case have one offset.
const CLOCKS: &str = "
    2027-03-13T00:00:00 | America/Chicago   | 0      | 86400    | 60   | -
    2027-03-14T00:00:00 | America/Chicago   | 0      | 86400    | 60   | 24 hours
    2027-11-07T00:00:00 | America/Chicago   | 0      | 86400    | 60   | 24 hours
    2027-03-15T00:00:00 | America/Chicago   | 0      | 86400    | 60   | -
    2027-03-15T00:00:00 | America/Chicago   | 86400  | 86400    | 60   | 24 hours
    2027-03-16T00:00:00 | America/Chicago   | 86400  | 86400    | 60   | -
    2027-03-14T00:00:00 | America/Chicago   | 86400  | 7200     | 60   | -
    2027-03-14T00:00:00 | America/Chicago   | 86400  | 7210     | 10   | 24 hours
    2027-01-12T00:00:00 | America/Chicago   | 0      | 31536000 | 3600 | 24 hours
    2027-01-12T00:00:00 | UTC               | 0      | 31536000 | 3600 | -
    2000-04-02T00:00:00 | America/St_Johns  | 0      | 60       | 60   | -
    2000-04-02T00:00:00 | America/St_Johns  | 0      | 70       | 10   | 24 hours
    2027-01-12T00:00:10 | America/Chicago   | 10     | 600      | 10   | -
    2027-01-12T00:00:10 | America/Chicago   | 0      | 600      | 10   | 2027-01-12T00:00:10
    2027-01-12T00:00:00 | America/Chicago   | 10     | 600      | 10   | 2027-01-11T23:59:50
    2027-01-12T12:00:00 | America/Chicago   | 0      | 600      | 10   | 2027-01-12T12:00:00
    2027-01-12T12:00:00 | America/Chicago   | 43200  | 600      | 10   | -
    2027-01-12T12:00:00 | America/Chicago   | 129600 | 600      | 10   | -
    2027-01-12T00:00:00 | America/Chicago   | 0      | 600      | 15   | step_s
    2027-01-12T00:00:00 | America/Chicago   | 0      | 600      | 1    | step_s
    2000-10-07T00:00:00 | America/Recife    | 0      | 864000   | 60   | 24 hours
    0011-01-01T00:00:00 | America/Chicago   | 0      | 600      | 10   | -
    9989-12-31T00:00:00 | Pacific/Auckland  | 86400  | 600      | 10   | -
";

/// A change exactly at the end is none, because no value of the case is there.
#[test]
fn a_case_runs_from_a_midnight_on_in_whole_steps_and_while_no_clock_changes() {
    for [start, zone, warmup_s, duration_s, step_s, reason] in rows(CLOCKS) {
        let clock = format!(
            r#""clock": {{"start": "{start}", "timezone": "{zone}", "duration_s": {duration_s}, "step_s": {step_s}}}"#
        );
        let text = file(0, 600, "");
        let its = text.lines().nth(5).unwrap().trim().trim_end_matches(',');
        let text = with(&text, its, &clock);
        let text = with(
            &text,
            r#""warmup_s": 0"#,
            &format!(r#""warmup_s": {warmup_s}"#),
        );
        if reason == "-" {
            let run = Run::of(&text);
            assert_eq!(run.it.plant.moment().time_of_day_ms, 0, "{clock}");
            assert_eq!(run.it.plant.moment().step, 0, "{clock}");
            continue;
        }
        let refusal = refusal(&text);
        let its = (refusal.name.word(), refusal.pointer.as_str(), refusal.line);
        assert_eq!(its, ("cannot-run-clock", "/clock", 6), "{clock}");
        assert!(refusal.reason.contains(reason), "{clock}: {refusal}");
    }
}

/// It stands in `source`, so it is told there.
#[test]
fn a_warm_up_that_is_no_whole_number_of_steps_is_refused_before_the_clock_is_looked_at() {
    for warmup_s in [1, 15, 86_395] {
        let refusal = refusal(&file(warmup_s, 600, ""));
        let its = (refusal.name.word(), refusal.pointer.as_str(), refusal.line);
        assert_eq!(its, ("cannot-run-clock", "/source", 5), "{warmup_s}");
        assert!(refusal.reason.contains("warmup_s"), "{refusal}");
    }
}

/// The reader has refused a length that is no multiple of `step_s`, so none that is no multiple of 10 gets to the plant.
#[test]
fn a_length_between_two_steps_never_gets_to_the_plant() {
    assert_eq!(place(&file(0, 605, "")), "6 bad-value /clock/duration_s");
}
