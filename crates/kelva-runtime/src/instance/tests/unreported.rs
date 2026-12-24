//! A step of the clock that only the trackers of a rule find. The clock never goes back, so each of these is planted: a
//! tracker knows of a reading that is still to come, or the engine has run a frame that is.

use std::sync::Barrier;
use std::thread;

use super::losses::{began, frame_as_is, held};
use super::panics::LOADING;
use super::*;

const STALE: HoldCause = HoldCause::Stale;

const BOTH: [WentBack; 2] = [WentBack::Reading, WentBack::Frame];

/// What the log and a parked rule say of it.
fn text(how: WentBack) -> &'static str {
    match how {
        WentBack::Reading => "a time is from before the last reading",
        WentBack::Frame => "the frame's time is before the engine's last frame",
    }
}

/// Rules that run on one table. Their frames are due at the same time.
struct Rules<const COUNT: usize> {
    table: Table,
    book: OrderBook,
    all: [Instance; COUNT],
}

impl<const COUNT: usize> Rules<COUNT> {
    /// All of them run, and each has had a frame.
    fn running() -> Self {
        let (table, book) = (Table::new(), OrderBook::default());
        let all = std::array::from_fn(|_| start_in(&book, &table));
        book.work_off();
        let mut rules = Self { table, book, all };
        rules.frames();
        rules
    }

    /// The next frame of each, on a new reading.
    fn frames(&mut self) -> [Frame; COUNT] {
        self.table.take(HIGH, None);
        self.frames_on_the_same_reading()
    }

    fn frames_on_the_same_reading(&mut self) -> [Frame; COUNT] {
        let frames = { self.all.each_mut() }.map(|it| frame_as_is(it, &self.table));
        self.table.clock.advance(PERIOD);
        frames
    }

    /// Lets the trackers of this one find a step in its next frame.
    fn plant(&self, which: usize, place: Place, how: WentBack) {
        let faults = &self.all[which].rule.program.faults;
        faults.go_back_at(place, how);
    }
}

/// The others hear of the first step within the same hour, and that is no first one of theirs.
#[test]
fn the_first_step_that_a_tracker_finds_makes_every_rule_wait_once_and_a_later_one_only_its_own() {
    for how in BOTH {
        let log = Log::new();
        let mut rules = Rules::<3>::running();
        rules.plant(0, Place::Judge, how);
        let [found, others @ ..] = rules.frames();
        assert_eq!(found.answer, held(STALE));
        assert_eq!(others.map(|it| began(&it)), [(1, 1, RunStart::Load); 2]);
        let says =
            "a fault rule has found a step of the clock that nobody reported, and starts fresh";
        let line = format!("ERROR {says} rule=\"MADE-UP\" run=1 step={}", text(how));
        assert_eq!(log.lines(), [line]);

        let waits = rules.frames_on_the_same_reading().map(|it| it.answer);
        assert_eq!(waits, [(); 3].map(|()| held(STALE)));
        for number in 0..3 {
            let runs = rules.frames().map(|it| began(&it));
            assert_eq!(runs, [(2, number, RunStart::ClockStep); 3]);
        }
        // The first of each other rule, and one more of the same an hour later.
        for (which, hours) in [(1, 0), (2, 0), (0, 1)] {
            rules.table.clock.advance(Duration::from_secs(3600) * hours);
            let mut runs = rules.frames().map(|it| it.run.number);
            rules.plant(which, Place::Judge, how);
            rules.frames();
            // It was not told of, and its own rule waits all the same.
            let waits = rules.frames_on_the_same_reading();
            assert_eq!(waits[which].answer, held(STALE));
            runs[which] += 1;
            assert_eq!(rules.frames().map(|it| it.run.number), runs);
        }
        assert_eq!((log.lines().len(), rules.table.losses.count()), (4, 1));
        rules.plant(0, Place::Judge, how);
        let why = Parked::ClockOutOfRange(text(how).to_owned());
        assert_eq!(rules.frames()[0].answer, parked::parked(why));
    }
}

/// It is settled and would say that there is a fault, or a run begins in it.
#[test]
fn a_frame_that_finds_a_step_says_nothing_on_its_reading_and_nor_does_the_next_one() {
    for (place, run, how) in [
        (Place::Judge, 1, WentBack::Reading),
        (Place::Judge, 1, WentBack::Frame),
        (Place::JudgeTheFirst, 2, WentBack::Reading),
    ] {
        let mut rules = Rules::<1>::running();
        for _ in 0..3 {
            rules.frames();
        }
        rules.table.clock.advance(PERIOD * (run - 1));
        rules.plant(0, place, how);
        let [found] = rules.frames();
        let [waits] = rules.frames_on_the_same_reading();
        for frame in [found, waits] {
            assert_eq!((frame.answer, frame.run.number), (held(STALE), run.into()));
            assert!(!frame.continuous && frame.outputs.is_empty());
        }
        let [fresh] = rules.frames();
        assert_eq!(began(&fresh), (u64::from(run) + 1, 0, RunStart::ClockStep));
        // The first, and one for the run that has gone on. A run that ends before its first frame leaves its own.
        assert_eq!(rules.all[0].rule.program.faults.makers().len(), 2);
    }
}

/// It waits for its first engine, or it panics after it has found the step.
#[test]
fn a_rule_that_finds_a_step_while_it_has_no_engine_goes_on_loading_and_the_step_is_told() {
    for (panics, cause) in [(false, RunStart::ClockStep), (true, RunStart::Panicked)] {
        let (table, book) = (Table::new(), OrderBook::default());
        let mut instance = start_in(&book, &table);
        let faults = Arc::clone(&instance.rule.program.faults);
        if panics {
            book.work_off();
            faults.panic_at(&[Place::Tracker]);
        }
        faults.go_back_at(Place::Judge, WentBack::Reading);
        let found = frame(&mut instance, &table, HIGH).answer;
        assert_eq!((found, table.losses.count()), (LOADING, 1));
        book.work_off();
        table.clock.advance(PERIOD);
        let runs = began(&frame(&mut instance, &table, HIGH));
        assert_eq!((runs, faults.panics_left()), ((2, 0, cause), 0));
    }
}

/// Each row: the frames that are held after the report, the panics and the accepted frames before a tracker finds a step.
/// What the instance has heard outlives its trackers, so a panic changes nothing.
#[test]
fn a_report_explains_a_step_until_a_frame_is_accepted_however_many_are_held_and_never_after_that() {
    for (held_frames, panics, accepted, how, is_explained) in [
        (0, 0, 0, WentBack::Reading, true),
        (1, 0, 0, WentBack::Reading, true),
        (3, 0, 0, WentBack::Reading, true),
        (2, 1, 0, WentBack::Reading, true),
        (0, 0, 1, WentBack::Reading, false),
        (2, 0, 3, WentBack::Reading, false),
        // No report explains a frame from before the last one of the engine.
        (0, 0, 0, WentBack::Frame, false),
    ] {
        let log = Log::new();
        let mut rules = Rules::<1>::running();
        rules.table.lose_an_hour();
        rules.table.clock.advance(A_MOMENT);
        for _ in 0..held_frames {
            let [waits] = rules.frames_on_the_same_reading();
            assert_eq!(waits.answer, held(STALE));
        }
        for _ in 0..panics {
            rules.all[0].rule.program.faults.panic_at(&[Place::Time]);
            rules.frames();
            rules.book.work_off();
        }
        for _ in 0..accepted {
            assert_eq!(rules.frames()[0].run.number, 2);
        }
        rules.plant(0, Place::Judge, how);
        rules.plant(0, Place::JudgeTheFirst, how);
        assert_eq!(rules.frames()[0].outputs.is_empty(), !is_explained);
        let found = u64::from(!is_explained);
        assert_eq!(rules.table.losses.count(), 1 + found);
        assert_eq!(log.lines().len() as u64, panics + found);
    }
}

/// Each row: the seconds at which it finds a step, or else panics, and whether the last of them parks it. None before does.
#[test]
fn a_second_step_within_an_hour_of_the_first_parks_the_rule_and_a_panic_does_not_count_for_it() {
    let rows: [(&[(u64, bool)], bool); 6] = [
        // In the next frame its own report comes back to it, and explains nothing. Otherwise it would go on for ever.
        (&[(100, true), (105, true)], true),
        (&[(100, true), (3695, true)], true),
        // Exactly an hour later it is a first one again.
        (&[(100, true), (3700, true)], false),
        (&[(100, true), (3705, true), (7300, true)], true),
        (&[(100, true), (110, false), (3695, true)], true),
        (&[(100, false), (110, true)], false),
    ];
    for (row, parks) in rows {
        let mut rules = Rules::<1>::running();
        for (number, (at, is_step)) in (1..).zip(row) {
            let now = rules.table.now().monotonic().since_origin();
            rules.table.clock.advance(Duration::from_secs(*at) - now);
            if *is_step {
                rules.plant(0, Place::Judge, WentBack::Reading);
            } else {
                rules.all[0].rule.program.faults.panic_at(&[Place::Time]);
            }
            rules.frames();
            let is_parked = rules.all[0].state() == InstanceState::Parked;
            assert_eq!(is_parked, parks && number == row.len(), "{row:?}, {at}");
            rules.book.work_off();
        }
    }
}

/// Each stands where its trackers judge until the other one is there too.
#[test]
fn of_two_rules_that_find_a_step_at_the_same_moment_exactly_one_tells_the_node() {
    for _ in 0..200 {
        let mut rules = Rules::<3>::running();
        rules.table.take(HIGH, None);
        let together = Arc::new(Barrier::new(2));
        for which in [0, 1] {
            let together = Arc::clone(&together);
            let faults = &rules.all[which].rule.program.faults;
            faults.act_at(Place::Judge, move || {
                together.wait();
            });
            rules.plant(which, Place::Judge, WentBack::Reading);
        }
        let table = &rules.table;
        thread::scope(|scope| {
            for it in &mut rules.all {
                scope.spawn(move || frame_as_is(it, table));
            }
        });
        assert_eq!(table.losses.count(), 1);
        // The third one may have heard of it in the same frame.
        table.clock.advance(PERIOD);
        for number in 0..2 {
            let runs = rules.frames().map(|it| began(&it));
            assert_eq!(runs, [(2, number, RunStart::ClockStep); 3]);
        }
    }
}
