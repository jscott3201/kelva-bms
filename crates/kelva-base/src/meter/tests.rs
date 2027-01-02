use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;
use std::thread;
use std::time::UNIX_EPOCH;

use super::*;
use crate::clock::SimulatedClock;
use crate::supervision::dying::die_again;

const AN_HOUR: Duration = Duration::from_secs(HOUR);

/// Longer than any answer takes, on a machine that stands still for a while.
const PATIENCE: Duration = Duration::from_secs(30);

/// A meter with one writer, on a clock that the test moves.
struct Scene {
    clock: SimulatedClock,
    meter: Meter,
    written: Written,
}

impl Scene {
    fn of(found: Found) -> Self {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH + AN_HOUR);
        let (meter, written) = (Meter::new(clock.clock()), Written::of(found));
        meter.add("a writer", Source::written(written.clone()));
        Self {
            clock,
            meter,
            written,
        }
    }

    /// Writes `bytes` in this hour, looks, and lets the hour end.
    fn an_hour_with(&self, bytes: u64) {
        self.written.add(bytes);
        self.meter.look();
        self.clock.advance(AN_HOUR);
    }

    /// The total and the figure a day.
    fn says(&self) -> [Reading; 2] {
        match self.meter.readings(PATIENCE).parts.remove(0).said {
            Said::Written { total, day, .. } => [total, day],
            said => panic!("{said:?}"),
        }
    }
}

const fn counted(bytes: u64) -> Reading {
    Reading::Known(bytes, Found::Counted)
}

const TOO_SHORT: Reading = Reading::Unknown(Reason::TooShort);

/// The hour that runs has more than any before it, so that it shows wherever it is counted in.
#[test]
fn a_day_is_unknown_for_24_hours_and_then_has_the_last_24_that_are_over_and_not_the_one_that_runs()
{
    let scene = Scene::of(Found::Counted);
    for hour in 0..60_u64 {
        assert_eq!(scene.meter.look(), hour);
        // Those of hour n are n + 1 bytes, so the last 24 are these.
        let day = || counted((hour - 23..=hour).sum());
        let day = if hour < 24 { TOO_SHORT } else { day() };
        let before = (1..=hour).sum::<u64>();
        assert_eq!(scene.says(), [counted(before), day], "hour {hour}");
        scene.written.add(hour + 1);
        scene.clock.advance(AN_HOUR - Duration::from_nanos(1));
        let now = [counted(before + hour + 1), day];
        assert_eq!(scene.says(), now, "end of hour {hour}");
        scene.clock.advance(Duration::from_nanos(1));
    }
}

#[test]
fn a_meter_says_when_it_was_made_however_late_somebody_asks() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    clock.advance(AN_HOUR);
    let (made, meter) = (clock.clock().now().monotonic(), Meter::new(clock.clock()));
    clock.advance(AN_HOUR);
    assert_eq!(meter.began(), made);
}

#[test]
fn an_hour_without_a_write_is_an_hour_of_zero_and_a_day_without_one_is_counted_as_zero() {
    let scene = Scene::of(Found::Counted);
    scene.an_hour_with(7);
    scene.an_hour_with(0);
    assert_eq!(scene.says(), [counted(7), TOO_SHORT]);
    (2..24).for_each(|_| scene.an_hour_with(0));
    assert_eq!(scene.says(), [counted(7), counted(7)]);
    scene.an_hour_with(0);
    assert_eq!(scene.says(), [counted(7), counted(0)]);
}

/// Nobody looks while a part hangs or the machine sleeps, and the clock goes on.
#[test]
fn what_was_written_while_nobody_looked_is_in_the_hour_in_which_it_is_seen_and_no_day_has_it_twice()
{
    for hours_without_a_look in [1_u32, 5, 23, 24, 25, 400] {
        let scene = Scene::of(Found::Counted);
        (0..30).for_each(|_| scene.an_hour_with(1));
        assert_eq!(scene.says()[1], counted(24));
        scene.written.add(1_000);
        scene.clock.advance(hours_without_a_look * AN_HOUR);
        // The hours between are empty, and the one that runs has all of it.
        let left = 24_u64.saturating_sub(hours_without_a_look.into());
        assert_eq!(scene.says(), [counted(1_030), counted(left)]);
        scene.clock.advance(AN_HOUR);
        let left = left.saturating_sub(1);
        assert_eq!(scene.says()[1], counted(1_000 + left));
        (0..23).for_each(|_| scene.an_hour_with(0));
        assert_eq!(scene.says()[1], counted(1_000));
        scene.an_hour_with(0);
        assert_eq!(scene.says()[1], counted(0));
    }
}

#[test]
fn a_number_says_how_it_was_found_and_a_writer_that_has_lost_count_has_none() {
    for (found, says) in [
        (Found::Counted, "7 counted"),
        (Found::Estimated, "7 estimated"),
        (Found::AtMost, "7 at_most"),
    ] {
        let scene = Scene::of(found);
        let told = || scene.says().map(|reading| reading.to_string());
        scene.an_hour_with(7);
        assert_eq!(told(), [says, "unknown too_short"]);
        (1..24).for_each(|_| scene.an_hour_with(0));
        assert_eq!(told(), [says; 2]);
        scene.written.is_lost(Reason::NotRead);
        scene.written.add(1);
        assert_eq!(told(), ["unknown not_read"; 2]);
        let total = scene.written.total();
        assert_eq!(total, Reading::Unknown(Reason::NotRead));
    }
    let early = Scene::of(Found::Counted);
    early.written.is_lost(Reason::NotRead);
    assert_eq!(early.says(), [Reading::Unknown(Reason::NotRead); 2]);
}

#[test]
fn a_writer_that_can_only_estimate_from_now_on_says_so_of_its_total_and_its_day_and_never_goes_back()
 {
    let scene = Scene::of(Found::Counted);
    (0..24).for_each(|_| scene.an_hour_with(1));
    let told = || scene.says().map(|reading| reading.to_string());
    assert_eq!(told(), ["24 counted"; 2]);
    scene.written.is_estimated();
    assert_eq!(told(), ["24 estimated"; 2]);
    (0..30).for_each(|_| scene.an_hour_with(1));
    assert_eq!(told(), ["54 estimated", "24 estimated"]);
    scene.written.is_lost(Reason::NotRead);
    assert_eq!(told(), ["unknown not_read"; 2]);
}

/// Those of the first hour are those of a start. A later one was not there in the hours before, and has no day of them.
#[test]
fn a_writer_that_is_added_later_has_no_day_until_24_whole_hours_are_over_since_then() {
    for (mut at, known_from) in [(0, 24), (3599, 24), (3600, 26), (30 * 3600 + 1800, 55)] {
        let scene = Scene::of(Found::Counted);
        scene.clock.advance(Duration::from_secs(at));
        let late = Written::of(Found::Counted);
        scene.meter.add("late", Source::written(late.clone()));
        for hour in at / 3600..known_from + 2 {
            late.add(1);
            let Said::Written { day, .. } = scene.meter.readings(PATIENCE).parts[1].said else {
                panic!("it writes");
            };
            let is_known = hour >= known_from;
            let expected = if is_known { counted(24) } else { TOO_SHORT };
            assert_eq!(day, expected, "{known_from}, {hour}");
            let next = (hour + 1) * 3600;
            scene.clock.advance(Duration::from_secs(next - at));
            at = next;
        }
    }
}

#[test]
fn only_the_parts_that_were_added_are_there_in_their_order_with_the_time_from_which_they_count() {
    let scene = Scene::of(Found::Counted);
    let other = Written::of(Found::Counted);
    other.add(3);
    scene.clock.advance(AN_HOUR);
    let other = Source::part_of("a writer", other);
    scene.meter.add("a part of it", other);
    let Readings { since, parts, .. } = scene.meter.clone().readings(PATIENCE);
    assert_eq!(since, UNIX_EPOCH + AN_HOUR);
    let names: Vec<_> = parts.iter().map(|part| part.name).collect();
    assert_eq!(names, ["a writer", "a part of it"]);
    let said = Said::Written {
        total: counted(3),
        day: TOO_SHORT,
        part_of: Some("a writer"),
    };
    assert_eq!(parts[1].said, said);
}

fn waits(seconds: u64) -> Answer {
    let command = Duration::from_secs(seconds);
    let other = Duration::ZERO;
    Answer::Waited(LongestWaits { command, other }, Found::Counted)
}

fn answers(meter: &Meter) -> Vec<Result<Answer, Reason>> {
    let parts = meter.readings(Duration::from_millis(200)).parts.into_iter();
    let answers = parts.map(|part| match part.said {
        Said::Answered(answer) => answer,
        said => panic!("{said:?}"),
    });
    answers.collect()
}

#[test]
fn a_part_that_never_answers_holds_up_no_other_and_is_not_asked_again_until_it_has_come_back() {
    let meter = Meter::new(SimulatedClock::starting_at(UNIX_EPOCH).clock());
    let (goes, may_go) = mpsc::channel::<()>();
    let (may_go, asked) = (Mutex::new(may_go), Arc::new(AtomicUsize::new(0)));
    let counts = Arc::clone(&asked);
    let hangs = move || {
        counts.fetch_add(1, Ordering::SeqCst);
        // Until the test lets go of its end.
        let _ = may_go.lock().unwrap().recv();
        waits(1)
    };
    meter.add("hangs", Source::asked(hangs));
    let caller = thread::current().id();
    let answers_on = move || {
        let thread = thread::current();
        assert!(thread.id() != caller && thread.name() == Some("kelva-meter"));
        waits(2)
    };
    meter.add("answers", Source::asked(answers_on));
    let mut looks = 0..100;
    // The first look may be over before the other has answered, on a machine that stands still.
    let has_answered = looks.any(|_| {
        let answers = answers(&meter);
        assert_eq!(answers[0], Err(Reason::NoAnswer));
        answers[1] == Ok(waits(2))
    });
    assert!(has_answered);
    assert_eq!(answers(&meter)[0], Err(Reason::NoAnswer));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    drop(goes);
    assert!(looks.any(|_| answers(&meter)[0] == Ok(waits(1))));
}

/// The second part shows that both have asked the first one, because they are asked in this order. Whoever waits by then is
/// to be woken. In a round where one of them does not wait yet that shows nothing, so there are several rounds. Every other
/// one is about memory.
#[test]
fn whoever_reads_while_another_one_does_has_the_answer_of_the_same_look_as_soon_as_it_is_there() {
    for round in 0..20 {
        let meter = Meter::new(SimulatedClock::starting_at(UNIX_EPOCH).clock());
        let asked: [Arc<AtomicUsize>; 2] = Default::default();
        let (goes, may_go) = mpsc::channel::<()>();
        let (counts, may_go) = (Arc::clone(&asked[0]), Mutex::new(may_go));
        let slow = move || {
            counts.fetch_add(1, Ordering::SeqCst);
            may_go.lock().unwrap().recv().unwrap();
        };
        let (slow, said) = if round % 2 == 0 {
            let slow = move || {
                slow();
                waits(1)
            };
            (Source::asked(slow), Said::Answered(Ok(waits(1))))
        } else {
            let slow = move || {
                slow();
                1
            };
            let said = Reading::Known(1, Found::Estimated);
            (Source::estimated(slow), Said::Memory(said))
        };
        let counts = Arc::clone(&asked[1]);
        let at_once = move || waits(counts.fetch_add(1, Ordering::SeqCst) as u64);
        meter.add("slow", slow);
        meter.add("at once", Source::asked(at_once));
        let began = Instant::now();
        thread::scope(|scope| {
            let reads = [1, 2].map(|number| {
                let read = scope.spawn(|| meter.readings(PATIENCE).parts.remove(0).said);
                while asked[1].load(Ordering::SeqCst) < number {
                    thread::yield_now();
                }
                read
            });
            goes.send(()).unwrap();
            for read in reads {
                assert_eq!(read.join().unwrap(), said);
            }
        });
        assert_eq!(asked[0].load(Ordering::SeqCst), 1);
        assert!(began.elapsed() < PATIENCE, "somebody was not woken");
    }
}

#[test]
fn ten_parts_that_hang_have_one_limit_together_and_not_one_each() {
    let meter = Meter::new(SimulatedClock::starting_at(UNIX_EPOCH).clock());
    let limit = Duration::from_secs(1);
    let hangs = || loop {
        thread::park();
    };
    for name in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"] {
        meter.add(name, Source::asked(hangs));
    }
    let began = Instant::now();
    let parts = meter.readings(limit).parts;
    let took = began.elapsed();
    let missing = Said::Answered(Err(Reason::NoAnswer));
    assert!(parts.len() == 10 && parts.iter().all(|part| part.said == missing));
    assert!((limit..5 * limit).contains(&took), "{took:?}");
}

/// It panics, answers, does both once more, and hangs from then on.
#[test]
fn a_part_that_panics_or_hangs_now_has_no_answer_and_never_gets_its_old_one() {
    let meter = Meter::new(SimulatedClock::starting_at(UNIX_EPOCH).clock());
    let asked = AtomicUsize::new(0);
    let ask = move || match asked.fetch_add(1, Ordering::SeqCst) {
        0 | 2 => panic!("a bug of the part"),
        1 | 3 => waits(1),
        _ => loop {
            thread::park();
        },
    };
    meter.add("part", Source::asked(ask));
    let reads = |limit| meter.readings(limit).parts.remove(0).said;
    let (none, answer) = (Said::Answered(Err(Reason::NoAnswer)), Ok(waits(1)));
    for _ in 0..2 {
        assert_eq!(reads(PATIENCE), none);
        assert_eq!(reads(PATIENCE), Said::Answered(answer.clone()));
    }
    for _ in 0..2 {
        assert_eq!(reads(Duration::from_millis(50)), none);
    }
}

/// Nobody has the thread of a look once it runs.
#[test]
fn a_look_that_dies_of_what_panics_again_ends_no_process_and_gives_no_answer_and_the_next_one_does()
{
    let meter = Meter::new(SimulatedClock::starting_at(UNIX_EPOCH).clock());
    let (tells, is_gone) = mpsc::channel();
    let asked = AtomicUsize::new(0);
    let ask = move || match asked.fetch_add(1, Ordering::SeqCst) {
        0 => die_again(tells.clone()),
        _ => waits(1),
    };
    meter.add("part", Source::asked(ask));
    let reads = || meter.readings(PATIENCE).parts.remove(0).said;
    assert_eq!(reads(), Said::Answered(Err(Reason::NoAnswer)));
    is_gone.recv_timeout(PATIENCE).unwrap();
    assert_eq!(reads(), Said::Answered(Ok(waits(1))));
}
