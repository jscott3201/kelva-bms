//! What is left when the thread that stores the entries dies.

use kelva_base::supervision::dying::die_again;

use super::*;

const PATIENCE: Duration = Duration::from_secs(30);

/// Entries whose thread is in the middle of its first one. It dies of what panics again as soon as the sender goes, and
/// the receiver hears of its end.
fn about_to_die(folder: &Folder) -> (Entries, Sender<()>, Receiver<()>) {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let mut all = Entries::start(clock.clock()).unwrap();
    all.keep(journal(folder));
    let (comes, has_come) = channel();
    let (lets_go, held) = channel::<()>();
    let (tells, is_gone) = channel();
    // Only the thread reads this clock until the stop, before each try.
    clock.after_reading(1, move || {
        comes.send(()).unwrap();
        let _ = held.recv();
        die_again(tells)
    });
    all.put(message(Part::Api));
    has_come.recv_timeout(PATIENCE).unwrap();
    (all, lets_go, is_gone)
}

fn died() -> Result<(), String> {
    Err("the thread that had the journal died of a panic".to_owned())
}

/// A plain thread whose handle is gone would end the process, and one that is joined would hand its panic to the stop.
#[test]
fn a_keeper_that_dies_of_what_panics_again_ends_no_process_before_or_after_its_entries_go() {
    for is_dropped_before in [true, false] {
        let folder = Folder::new();
        let (mut all, lets_go, is_gone) = about_to_die(&folder);
        if is_dropped_before {
            drop(all);
            drop(lets_go);
            is_gone.recv_timeout(PATIENCE).unwrap();
        } else {
            drop(lets_go);
            is_gone.recv_timeout(PATIENCE).unwrap();
            all.put(message(Part::Scan));
            assert_eq!(without_room_so_far(&all), 1);
            assert_eq!(all.stop(last()), died());
        }
        // Not even the entry of the stop: the journal went with the thread.
        assert_eq!(entries(&folder), []);
    }
}

#[test]
fn a_stop_waits_for_the_keeper_and_says_so_when_that_dies_meanwhile() {
    let folder = Folder::new();
    let (all, lets_go, is_gone) = about_to_die(&folder);
    let called = Arc::clone(&all.stop);
    let (tells, told) = channel();
    thread::spawn(move || tells.send(all.stop(last())));
    let began = Instant::now();
    while !called.is_called() {
        assert!(began.elapsed() < PATIENCE, "nobody called the stop");
        thread::yield_now();
    }
    // One that did not wait would have said something by now.
    let early = told.recv_timeout(Duration::from_millis(50));
    assert!(early.is_err(), "{early:?}");
    drop(lets_go);
    is_gone.recv_timeout(PATIENCE).unwrap();
    assert_eq!(told.recv_timeout(PATIENCE).unwrap(), died());
    assert_eq!(entries(&folder), []);
}
