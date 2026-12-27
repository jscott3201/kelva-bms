//! A run that holds the store for too long, and one that is silent while it is there.

use super::*;

/// The first run is over for that, whether it ends by itself or not. What it does later is not the doing of the next one.
#[test]
fn a_run_that_holds_the_store_is_given_up_and_the_next_one_that_does_so_in_ten_minutes_parks_the_part()
 {
    for has_ended in [false, true] {
        let log = Log::new();
        let mut tried = Tried::new(SPEC);
        assert_eq!(tried.holds(1, has_ended), ChildState::BackingOff);
        assert_eq!(tried.hanging(), usize::from(!has_ended));
        let first = tried.run(0);
        tried.backs_off(1);
        tried.until(ChildState::Running);
        first.own_trips.store(9, Ordering::Relaxed);
        for _ in 0..500 {
            tried.newest().heartbeat.mark();
            assert_eq!(tried.look_after(SECOND), ChildState::Running);
        }
        assert_eq!(tried.holds(1, has_ended), ChildState::Parked);
        let line = |after, cause| format!("before=running after={after} cause=\"{cause}\"");
        let lines = [
            line("backing_off", "held_the_store"),
            line("parked", "held_the_store_twice"),
        ];
        assert_eq!(lines.map(|line| log.with(&line).len()), [1, 1]);
        assert_eq!(log.with("ended_unasked"), [""; 0]);
    }
}

#[test]
fn two_holds_of_the_store_at_one_look_park_a_part_at_once_and_two_with_ten_minutes_between_do_not()
{
    let mut tried = Tried::new(SPEC);
    assert_eq!(tried.holds(2, true), ChildState::Parked);

    let mut tried = Tried::new(SPEC);
    tried.holds(1, true);
    tried.backs_off(1);
    tried.until(ChildState::Running);
    for _ in 0..600 {
        tried.newest().heartbeat.mark();
        assert_eq!(tried.look_after(SECOND), ChildState::Running);
    }
    assert_eq!(tried.holds(1, true), ChildState::BackingOff);
}

#[test]
fn a_run_that_holds_the_store_and_ends_in_the_middle_of_a_look_has_not_ended_unasked() {
    let log = Log::new();
    let mut tried = Tried::new(SPEC);
    let run = tried.newest();
    run.ends_when_asked.store(true, Ordering::Relaxed);
    assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
    let line = "after=backing_off cause=\"held_the_store\"";
    assert_eq!(log.with(line).len(), 1);
}

/// Four runs fail one after the other, all of them at the store or all elsewhere. One that hangs ends before the next.
#[test]
fn only_a_silence_at_the_store_never_parks_a_part_and_every_other_failure_there_or_elsewhere_does()
{
    let is_silent = |tried: &mut Tried| {
        while tried.look_after(SECOND) == ChildState::Running {}
        tried.state()
    };
    let ends = |tried: &mut Tried| tried.ends();
    let holds_and_ends = |tried: &mut Tried| tried.holds(1, false);
    let backs_off = ChildState::BackingOff;
    type Fails = fn(&mut Tried) -> ChildState;
    let rows: [(Fails, bool, Fails, ChildState); 4] = [
        (is_silent, true, is_silent, backs_off),
        (is_silent, false, is_silent, ChildState::Parked),
        (ends, true, ends, ChildState::Parked),
        (holds_and_ends, true, ends, ChildState::Parked),
    ];
    for (number, (first, is_there, others, expected)) in rows.into_iter().enumerate() {
        let mut tried = Tried::new(SPEC);
        for (count, fails) in [first, others, others, others].into_iter().enumerate() {
            let run = tried.newest();
            run.is_at_the_store.store(is_there, Ordering::Relaxed);
            let state = fails(&mut tried);
            run.has_ended.store(true, Ordering::Relaxed);
            if count == 3 {
                assert_eq!(state, expected, "{number}");
                break;
            }
            tried.backs_off(1 << count);
            tried.until(ChildState::Running);
        }
    }
}

/// It is about to end, and only the one from before hangs.
#[test]
fn a_run_that_holds_the_store_beside_one_that_hangs_is_no_second_one_that_hangs() {
    let mut tried = Tried::new(SPEC);
    while tried.look_after(SECOND) == ChildState::Running {}
    tried.backs_off(1);
    tried.until(ChildState::Running);
    assert_eq!(tried.holds(1, false), ChildState::BackingOff);
    assert_eq!(tried.hanging(), 2);
}

/// No look has found it. The supervisor keeps nothing that the service was to be started with.
#[tokio::test]
async fn a_stop_tells_of_a_run_that_has_held_the_store_and_lets_go_of_the_service() {
    let log = Log::new();
    let mut tried = Tried::new(SPEC);
    let run = tried.newest();
    run.own_trips.store(1, Ordering::Relaxed);
    run.has_ended.store(true, Ordering::Relaxed);
    let children = std::mem::take(&mut tried.watched.children);
    let node = super::ending::by_hand(children, &Exits::default());
    let ends = node.take(CHILD).unwrap();
    assert_eq!(ends.await, Ok(()));
    assert_eq!(
        log.with("after=backing_off cause=\"held_the_store\"").len(),
        1
    );
    assert_eq!(Arc::strong_count(&tried.shared), 1);
}
