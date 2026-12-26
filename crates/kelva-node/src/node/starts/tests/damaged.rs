//! What is counted when the journal cannot give everything, and in a journal that is long.

use std::time::Instant;

use super::*;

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
        for is_gone in [false, true] {
            let house = three_starts();
            let (entry, _) = house.starts[spoilt];
            if is_gone {
                house.tamper(&format!(
                    "DELETE FROM base_journal WHERE sequence = {entry}"
                ));
            } else {
                house.damage(entry);
            }
            assert_eq!(house.look(), all_of(3, 0), "{spoilt} {is_gone}");
        }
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
        for is_gone in [false, true] {
            let mut house = House::new();
            house.start();
            house.wait(run);
            house.stop();
            house.wait(MINUTE);
            house.start();
            let (entry, _) = house.starts[1];
            if is_gone {
                house.tamper(&format!(
                    "DELETE FROM base_journal WHERE sequence = {entry}"
                ));
            } else {
                house.damage(entry);
            }
            assert_eq!(house.look(), all_of(expected, 0), "{run:?} {is_gone}");
        }
    }
}

/// The box was on for two hours before the second start, of which only the end is left. Its clock says nothing of the first run,
/// which was of another boot.
#[test]
fn what_is_left_of_a_start_that_is_gone_is_not_compared_with_the_clock_of_another_boot() {
    let mut house = House::new();
    house.start();
    house.wait(MINUTE);
    house.stop();
    house.is_off(MINUTE);
    house.wait(2 * AN_HOUR);
    house.start();
    house.stop();
    house.start();
    let (gone, _) = house.starts[1];
    house.tamper(&format!("DELETE FROM base_journal WHERE sequence = {gone}"));
    assert_eq!(house.look(), all_of(3, 1));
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

/// The entry of the second start is right, and the index by the kinds has another number for it.
#[test]
fn a_journal_that_cannot_be_read_is_unknown_unless_three_starts_were_found_before_the_damage() {
    let at_least = |starts| {
        let starts = all_of(starts, 0);
        starts.map(|starts| Starts {
            is_at_least: true,
            ..starts
        })
    };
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
