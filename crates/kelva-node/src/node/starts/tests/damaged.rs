//! What is counted when the journal cannot give everything, and in a journal that is long.

use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::Instant;

use kelva_base::journal::{Broken, Damage, NoEntry};
use kelva_base::store::faults::At;

use super::super::Counted;
use super::*;

/// So many in one boot, and nobody knows whether there are more.
fn at_least(starts: u32) -> Result<Starts, Reason> {
    all_of(starts, 0).map(|starts| Starts {
        is_at_least: true,
        ..starts
    })
}

/// Three starts, twenty minutes apart. Each run has an entry of its start, one after ten minutes, and one of its end.
fn three_starts() -> House {
    let mut house = House::new();
    for _ in 0..2 {
        house.start();
        house.wait(10 * MINUTE);
        house.note();
        house.stop();
        house.wait(10 * MINUTE);
    }
    house.start();
    house
}

/// Whichever of the three it is. Without it the first of them would be the second one.
#[test]
fn a_start_whose_entry_is_damaged_or_gone_counts() {
    for spoilt in 0..3 {
        for spoil in [House::damage, House::lose] {
            let house = three_starts();
            let (entry, _) = house.starts[spoilt];
            spoil(&house, entry);
            assert_eq!(house.look(), all_of(3, 0), "{spoilt}");
        }
    }
}

/// Five starts, of which some are gone and one may be damaged. Whether a run has left something else does not matter: the
/// numbers say how many there were, also before the first one that is left and before this one, which knows its own number.
#[test]
fn as_many_starts_are_counted_as_the_numbers_say_however_many_of_them_are_gone() {
    for (gone, damaged) in [
        (&[1][..], Some(3)),
        (&[1, 2], None),
        (&[1, 2], Some(3)),
        (&[0, 1, 2], None),
        (&[4], None),
        (&[2, 3, 4], None),
        (&[0, 1, 2, 3, 4], None),
    ] {
        for notes in [false, true] {
            let mut house = House::new();
            for _ in 0..5 {
                house.start();
                if notes {
                    house.note();
                }
                house.wait(10 * MINUTE);
            }
            for start in gone {
                house.lose(house.starts[*start].0);
            }
            if let Some(start) = damaged {
                house.damage(house.starts[start].0);
            }
            assert_eq!(house.look(), all_of(5, 0), "{gone:?} {notes}");
        }
    }
    // Gaps that no node has made. There is no more than there can be, and the first start is beyond the hundredth.
    for number in [100_u64, 5_000_000_000] {
        let mut house = House::new();
        house.start();
        house.is_off(MINUTE);
        house.tamper(&format!(
            "UPDATE sqlite_sequence SET seq = {number} WHERE name = 'base_start'"
        ));
        house.start();
        assert_eq!(house.look(), at_least(100), "{number}");
    }
}

/// The one before the damaged start is as old as the clock of the boot says, and the damaged one is not older than the one after
/// it, as far as anybody knows.
#[test]
fn a_start_whose_entry_is_damaged_adds_no_time_and_takes_none_away() {
    for (before, expected) in [(30 * MINUTE, 3), (30 * MINUTE + A_MOMENT, 2)] {
        let mut house = House::new();
        house.start();
        house.wait(before);
        house.start();
        house.wait(30 * MINUTE);
        house.start();
        house.damage(house.starts[1].0);
        assert_eq!(house.look(), all_of(expected, 0));
    }
    // The run of the damaged one was longer than an hour, and nobody can say so.
    let mut house = House::new();
    house.start();
    house.wait(2 * AN_HOUR);
    house.stop();
    house.is_off(MINUTE);
    house.start();
    house.damage(house.starts[0].0);
    assert_eq!(house.look(), all_of(2, 0));
}

/// Nobody can compare the start before it with a clock that cannot be read. So the length of its run counts.
#[test]
fn without_the_entry_of_this_start_the_run_before_it_counts_for_as_long_as_it_was() {
    for (run, expected) in [(AN_HOUR, 2), (AN_HOUR + A_MOMENT, 1)] {
        for spoil in [House::damage, House::lose] {
            let mut house = House::new();
            house.start();
            house.wait(run);
            house.stop();
            house.wait(MINUTE);
            house.start();
            let (entry, _) = house.starts[1];
            spoil(&house, entry);
            assert_eq!(house.look(), all_of(expected, 0), "{run:?}");
        }
    }
}

/// The box was on for two hours before the second start, of which only the end is left. Its clock says nothing of the first run,
/// which was of another boot. That holds too when both have the same number.
#[test]
fn what_is_left_of_a_start_that_is_gone_is_not_compared_with_the_clock_of_another_boot() {
    for begins_again in [false, true] {
        let mut house = House::new();
        house.start();
        house.wait(MINUTE);
        house.stop();
        house.is_off(MINUTE);
        house.wait(2 * AN_HOUR);
        if begins_again {
            house.numbers_begin_again();
        }
        house.start();
        house.stop();
        house.start();
        house.lose(house.starts[1].0);
        assert_eq!(house.look(), all_of(3, 1), "{begins_again}");
    }
}

/// The box was switched off after the first run, which has more than one entry.
#[test]
fn a_run_whose_last_entry_is_damaged_ends_with_the_nearest_one_that_can_be_read() {
    let house = |last: Duration| {
        let mut house = House::new();
        house.start();
        house.wait(AN_HOUR);
        house.note();
        house.wait(last);
        house.stop();
        house.is_off(MINUTE);
        house.start();
        house
    };
    // An hour and a moment is too long, and an hour is not.
    let whole = house(A_MOMENT);
    assert_eq!(whole.look(), all_of(1, 0));
    whole.damage(whole.starts[1].0 - 1);
    assert_eq!(whole.look(), all_of(2, 1));
    let long_before = house(DAY);
    long_before.damage(long_before.starts[1].0 - 1);
    assert_eq!(long_before.look(), all_of(2, 1));
}

/// Its last entries are damaged, and the one before them says that it was long.
#[test]
fn a_run_of_which_the_last_64_entries_cannot_be_read_has_no_length() {
    for (damaged, expected) in [(63, all_of(1, 0)), (64, all_of(2, 1))] {
        let mut house = House::new();
        house.start();
        house.wait(DAY);
        (0..65).for_each(|_| house.note());
        house.is_off(MINUTE);
        house.start();
        let (entry, _) = house.starts[1];
        (1..=damaged).for_each(|back| house.damage(entry - back));
        assert_eq!(house.look(), expected, "{damaged}");
    }
}

/// The disk fails under the second start. What was found before that is of one moment, and it stays.
#[test]
fn three_starts_that_were_found_before_an_error_of_the_disk_are_three_and_the_log_has_the_error() {
    for (after_it, expected) in [
        (2, Err(Reason::NotRead)),
        (3, at_least(3)),
        (4, at_least(4)),
    ] {
        let mut house = House::new();
        // So many entries that no other start is on its page, and that the first entry of another kind is not there either.
        for _ in 0..2 {
            house.start();
            (0..60).for_each(|_| house.note());
        }
        (0..after_it).for_each(|_| house.start());
        house.break_the_disk_under(house.starts[1].0);
        let log = Log::new();
        assert_eq!(house.look(), expected, "{after_it}");
        let why = "WARN not every start in the journal could be read error=the node store: disk I/O error";
        assert_eq!(log.with("WARN"), [why]);
    }
}

/// No index of a store says that today. The look ends there all the same, and without a panic.
#[test]
fn a_damaged_entry_that_is_not_further_back_ends_the_look() {
    // The entry of this start is 8, and that of the one before it is 7.
    for before_it in [i64::MIN, -1, 0, 7, 8, i64::MAX] {
        let start_up_to = |up_to| {
            let sequence = if up_to == 6 { before_it } else { 7 };
            let how = Damage::Unreadable;
            Err(NoEntry::Damaged(Broken { sequence, how }))
        };
        let mut counted = Counted::THIS_START;
        let ended = counted.go_back((3, 8), start_up_to, |_| Ok(None));
        assert!(matches!(ended, Err(NoEntry::Store(_))), "{before_it}");
        assert_eq!((counted.starts, counted.when(true)), (2, None));
    }
}

/// Whoever stops the node lets go of the store on the task that runs the node.
#[test]
fn a_look_that_hangs_holds_nobody_up_who_lets_go_of_the_store() {
    let mut house = House::new();
    house.start();
    let starts = house.at_the_last_start();
    let (is_there, looks) = mpsc::channel();
    let (goes_on, may_go_on) = mpsc::channel::<()>();
    let may_go_on = Mutex::new(may_go_on);
    house.store.put_in(At::TheReading, move || {
        let _ = is_there.send(());
        // It ends when the test does.
        let _ = may_go_on.lock().map(|it| it.recv());
    });
    let look = starts.clone();
    let look = thread::spawn(move || look.look());
    let limit = Duration::from_secs(20);
    looks.recv_timeout(limit).unwrap();
    let (tell, told) = mpsc::channel();
    let let_go = starts.clone();
    thread::spawn(move || tell.send(let_go.let_go().is_some()));
    assert_eq!(told.recv_timeout(limit), Ok(false));
    assert_eq!(starts.found(), None);
    drop(goes_on);
    assert_eq!(look.join().unwrap(), all_of(1, 0));
}

/// The entry of the second start is right, and the index by the kinds has another number for it.
#[test]
fn a_journal_that_cannot_be_read_is_unknown_unless_three_starts_were_found_before_the_damage() {
    for (after_it, expected) in [
        (1, Err(Reason::NotRead)),
        (2, Err(Reason::NotRead)),
        (3, at_least(3)),
        (4, at_least(4)),
    ] {
        let mut house = House::new();
        for _ in 0..2 + after_it {
            house.start();
            house.note();
        }
        assert_eq!(house.look(), all_of(2 + after_it, 0));
        spoil_the_index(&house.folder.store(), house.starts[1].0);
        assert_eq!(house.look(), expected, "{after_it}");
    }
}

/// Whoever closes a store last takes its log away.
#[test]
fn the_store_can_close_once_somebody_has_looked_or_it_was_let_go() {
    for looks in [true, false] {
        let mut house = House::new();
        house.start();
        house.running = None;
        let starts = house.at_the_last_start();
        let expected = if looks {
            all_of(1, 0)
        } else {
            drop(starts.let_go());
            Err(Reason::NoAnswer)
        };
        assert_eq!(starts.look(), expected);
        let House { folder, store, .. } = house;
        drop(store);
        assert!(!folder.store().with_file_name("node.db-wal").exists());
        assert_eq!(starts.look(), expected);
    }
}

/// The entries between the starts are copies, so none of them can be read. Nobody has to.
#[test]
fn the_starts_are_found_in_a_journal_of_a_hundred_thousand_entries() {
    let mut house = House::new();
    for _ in 0..3 {
        house.start();
        house.wait(MINUTE);
        house.note();
        house.tamper(
            "WITH RECURSIVE number(it) AS (SELECT 1 UNION ALL SELECT it + 1 FROM number WHERE it < 33333)
             INSERT INTO base_journal SELECT (SELECT max(sequence) FROM base_journal) + it, previous_hash,
                 at_utc_us, recorded_late, clock_trusted, start, boot, boot_ns, source_utc_us, kind, operation,
                 actor_kind, actor, actor_name, actor_sponsor, actor_session, actor_origin, actor_known, subject,
                 subject_kind, outcome, reason, body, hash
             FROM number, (SELECT * FROM base_journal ORDER BY sequence DESC LIMIT 1)",
        );
        house.stop();
    }
    house.start();
    assert!(house.last_entry() > 100_000);
    let began = Instant::now();
    assert_eq!(house.look(), all_of(4, 0));
    let took = began.elapsed();
    println!("{} entries, {took:?}", house.last_entry());
}
