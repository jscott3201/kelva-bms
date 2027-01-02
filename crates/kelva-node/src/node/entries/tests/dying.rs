//! What is left when the thread that stores the entries dies.

use kelva_base::supervision::dying::die_again;

use super::*;

const PATIENCE: Duration = Duration::from_secs(30);

/// Whoever has what the thread died of ends the process with it, unless the thread itself has let go of it.
#[test]
fn a_keeper_that_dies_of_what_panics_again_ends_no_process_before_or_after_its_entries_go() {
    for is_dropped_before in [true, false] {
        let folder = Folder::new();
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let mut all = Entries::start(clock.clock()).unwrap();
        all.keep(journal(&folder));
        let (comes, has_come) = channel();
        let (lets_go, held) = channel::<()>();
        let (tells, is_gone) = channel();
        // Only the thread reads this clock, before each try.
        clock.after_reading(1, move || {
            comes.send(()).unwrap();
            let _ = held.recv();
            die_again(tells)
        });
        all.put(message(Part::Api));
        has_come.recv_timeout(PATIENCE).unwrap();
        if is_dropped_before {
            drop(all);
            drop(lets_go);
            is_gone.recv_timeout(PATIENCE).unwrap();
        } else {
            drop(lets_go);
            is_gone.recv_timeout(PATIENCE).unwrap();
            all.put(message(Part::Scan));
            assert_eq!(without_room_so_far(&all), 1);
            let died = "the thread that had the journal died of a panic".to_owned();
            assert_eq!(all.stop(last()), Err(died));
        }
        // Not even the entry of the stop: the journal went with the thread.
        assert_eq!(entries(&folder), []);
    }
}
