//! A child that is a task on the runtime of the services: while that does nothing, and when some of its tasks hang. The test says what became
//! of the wake-up.

use kelva_base::supervision::RunsOn;

use super::*;

/// Three of its starts may hang, and it is never parked. It has less time to end, so that the tests are shorter.
const TASK: ChildSpec = ChildSpec {
    stop_limit: SECOND.saturating_mul(3),
    ..specs::API
};

impl Tried {
    /// What the looks from here on know of the runtime of the services.
    fn the_services_answer(&mut self, answer: Answer) {
        self.watched.children.answers.services = Some(answer);
    }

    /// Looks a second apart while the runtime does nothing and then everything late, for much longer than any limit. The
    /// child stays as it is.
    fn while_the_runtime_is_silent(&mut self) {
        let (state, begun, given_up) = (self.state(), self.begun(), self.given_up());
        for answer in [Answer::Nothing, Answer::Late] {
            self.the_services_answer(answer);
            for _ in 0..100 {
                assert_eq!(self.look_after(SECOND), state);
            }
        }
        assert_eq!((self.begun(), self.given_up()), (begun, given_up));
        self.the_services_answer(Answer::InTime);
    }

    fn given_up(&self) -> usize {
        seen(&self.shared).given_up
    }

    /// Nothing marks a heartbeat until the run or the start is given up for that.
    fn falls_silent(&mut self) {
        let is_given_up = (0..100).any(|_| self.look_after(SECOND) == ChildState::BackingOff);
        assert!(is_given_up, "{:?}", self.state());
    }
}

/// Neither is it judged in the first look after that: what counts is how long it was silent before.
#[test]
fn a_service_on_the_runtime_is_no_more_silent_when_the_runtime_was_than_it_was_before() {
    let mut tried = Tried::new(TASK);
    for _ in 2..TASK.stall_limit.as_secs() {
        assert_eq!(tried.look_after(SECOND), ChildState::Running);
    }
    tried.while_the_runtime_is_silent();
    assert_eq!(tried.look_after(SECOND), ChildState::Running);
    assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
}

/// The loader and the recorder are threads, and no worker that is blocked holds them up.
#[test]
fn a_service_with_threads_of_its_own_and_a_core_part_are_judged_while_the_runtime_is_silent() {
    let mut tried = Tried::new(SPEC);
    tried.the_services_answer(Answer::Nothing);
    for _ in 1..SPEC.stall_limit.as_secs() {
        assert_eq!(tried.look_after(SECOND), ChildState::Running);
    }
    assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);

    let (mut watched, _silent) = Watched::with_driver();
    assert_eq!(specs::DRIVER.runs_on, RunsOn::ItsRuntime);
    watched.children.answers.services = Some(Answer::Nothing);
    assert!(watched.stalls_after(Part::Driver).is_some());
}

/// It has another one. The process ends soon, and this is what the API goes by until then.
#[test]
fn a_service_on_the_runtime_of_the_services_is_judged_while_that_of_the_core_is_silent() {
    let mut tried = Tried::new(TASK);
    tried.watched.children.answers = Answers {
        core: Some(Answer::Nothing),
        services: Some(Answer::InTime),
    };
    tried.falls_silent();
}

/// It is found in the first look after that, and its wait begins then.
#[test]
fn an_end_while_the_runtime_is_silent_is_found_and_counted_when_that_goes_on() {
    let mut tried = Tried::new(TASK);
    tried.newest().has_ended.store(true, Ordering::Relaxed);
    tried.while_the_runtime_is_silent();
    assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
    assert_eq!(tried.given_up(), 1);
    tried.backs_off(1);
}

#[test]
fn a_start_is_neither_begun_nor_judged_while_the_runtime_is_silent() {
    let mut tried = Tried::new(TASK);
    let _lets_go = tried.next(Way::Elsewhere);
    tried.ends();
    // Its wait is over long before the runtime goes on.
    tried.while_the_runtime_is_silent();
    assert_eq!(tried.begun(), 0);
    assert_eq!(tried.look_after(SECOND), ChildState::Starting);
    wait_until("the start has begun", || tried.begun() == 1);
    for _ in 2..TASK.stall_limit.as_secs() {
        assert_eq!(tried.look_after(SECOND), ChildState::Starting);
    }
    tried.while_the_runtime_is_silent();
    assert_eq!(tried.look_after(SECOND), ChildState::Starting);
    assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
}

/// It could not end meanwhile, however much it wanted to.
#[test]
fn a_task_that_was_given_up_is_not_aborted_for_the_time_in_which_the_runtime_was_silent() {
    let mut tried = Tried::new(TASK);
    let task = tried.newest();
    tried.falls_silent();
    let is_aborted = || task.is_aborted.load(Ordering::Relaxed);
    // The next one runs a second later.
    tried.backs_off(1);
    tried.until(ChildState::Running);
    tried.while_the_runtime_is_silent();
    tried.look_after(SECOND);
    assert!(!is_aborted());
    tried.look_after(SECOND);
    assert!(is_aborted());
}

/// The stop has begun, and the runtime does nothing. What the start hands over would be the part otherwise.
#[test]
fn a_start_is_given_up_when_a_stop_begins_also_while_the_runtime_is_silent() {
    let mut tried = Tried::new(TASK);
    let lets_go = tried.next(Way::Elsewhere);
    tried.ends();
    tried.backs_off(1);
    tried.the_services_answer(Answer::Nothing);
    tried.is_asked = true;
    assert_eq!(tried.look_after(SECOND), ChildState::Starting);
    assert_eq!(tried.given_up(), 2);
    drop(lets_go);
    wait_until("it is ended", || {
        let runs = &seen(&tried.shared).runs;
        runs.get(1)
            .is_some_and(|run| run.is_gone.load(Ordering::Relaxed))
    });
}

/// Each of them keeps a worker. One comes back in the end, and nothing is left of it.
#[test]
fn tasks_that_hang_keep_no_start_away_and_each_is_told_and_forgotten_when_it_has_ended() {
    let log = Log::new();
    let mut tried = Tried::new(TASK);
    for seconds in [1, 2, 4, 8] {
        tried.falls_silent();
        assert_eq!(tried.hanging(), 0);
        tried.backs_off(seconds);
        tried.until(ChildState::Running);
    }
    let is_gone = |tried: &Tried, at: usize| tried.run(at).is_gone.load(Ordering::Relaxed);
    for _ in 0..40 {
        tried.newest().heartbeat.mark();
        assert_eq!(tried.look_after(SECOND), ChildState::Running);
    }
    assert!((0..4).all(|at| !is_gone(&tried, at)));
    let told = |words| log.with(words).len();
    let (lost, free) = ("keeps a worker", "is free again");
    assert_eq!((told(lost), told(free)), (4, 0));
    tried.run(2).has_ended.store(true, Ordering::Relaxed);
    tried.look_after(Duration::ZERO);
    assert_eq!(
        [0, 1, 2, 3].map(|at| is_gone(&tried, at)),
        [false, false, true, false]
    );
    assert_eq!((told(lost), told(free)), (4, 1));
}

/// It has five seconds for that after its abort. A thread has a line for no part of this.
#[test]
fn a_task_that_ends_soon_after_its_abort_and_a_thread_that_hangs_are_no_lost_workers() {
    let log = Log::new();
    let mut tried = Tried::new(TASK);
    let task = tried.newest();
    tried.falls_silent();
    for _ in 0..7 {
        tried.look_after(SECOND);
    }
    task.has_ended.store(true, Ordering::Relaxed);
    tried.look_after(SECOND);

    let mut tried = Tried::new(SPEC);
    tried.falls_silent();
    for _ in 0..60 {
        tried.newest().heartbeat.mark();
        tried.look_after(SECOND);
    }
    assert_eq!(log.with("worker"), [""; 0]);
}

/// Its failures alone park it, although it has no room for a single thread that hangs.
#[test]
fn a_task_that_hangs_parks_no_part_with_a_limit_before_it_has_failed_too_often() {
    let mut tried = Tried::new(ChildSpec {
        restart_limit: SPEC.restart_limit,
        hanging_limit: 1,
        ..TASK
    });
    for seconds in [1, 2, 4] {
        tried.falls_silent();
        tried.backs_off(seconds);
        tried.until(ChildState::Running);
    }
    assert!((0..100).any(|_| tried.look_after(SECOND) == ChildState::Parked));
}

/// The threads of its starts are its own, and each of them stays for as long as what it waits for.
#[test]
fn three_starts_that_hang_keep_the_next_one_away_until_one_of_them_has_ended() {
    let mut tried = Tried::new(TASK);
    // A task that hangs beside them does not count.
    tried.falls_silent();
    let mut held = Vec::new();
    for (count, seconds) in [1, 2, 4].into_iter().enumerate() {
        held.push(tried.next(Way::Elsewhere));
        tried.backs_off(seconds);
        tried.falls_silent();
        assert_eq!(tried.hanging(), count + 1);
    }
    for _ in 0..2000 {
        assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
    }
    assert_eq!(tried.begun(), 3);
    held.pop();
    tried.until(ChildState::Running);
    assert_eq!((tried.begun(), tried.hanging()), (4, 2));
}
