//! That a check finds the same in many calls as in one, wherever each of them ends.

use super::*;

/// A range that cannot be read is one break, given by the call that comes to its end. Until then the place has it.
#[test]
fn a_range_in_which_two_calls_end_is_one_break() {
    let folder = stored(&vec![bare(); 8100]);
    let does = format!("{GARBLE} BETWEEN 5000 AND 7999; {ALTER} = 8050");
    drop(tamper(&folder, &does));
    let reader = read(&folder);
    let up_to = |place: ChainPlace, next: i64| {
        let mut left = next - place.next();
        let is_over = || {
            left -= 1;
            left == 0
        };
        let checked = walk(&reader, place, 1, is_over);
        assert_eq!(
            (checked.place.next(), &checked.stopped),
            (next, &Stopped::Time)
        );
        checked
    };
    let (first, how, tried) = (5000, Damage::Unreadable, 0);
    let open = Before::OpenBreak(OpenBreak { first, how, tried });

    let one = up_to(ChainPlace::BEGINNING, 5500);
    assert_eq!((&*one.breaks, one.place.before()), (&[][..], open));
    assert_eq!(reached(&one), Some(4999));
    let two = up_to(one.place, 7000);
    assert_eq!((&*two.breaks, two.place.before()), (&[][..], open));
    assert_eq!(reached(&two), None);
    let three = walk(&reader, two.place, 1, || false);
    let expected = [
        (5000, Some(7999), Damage::Unreadable),
        (8050, Some(8050), Damage::Altered),
    ];
    assert_eq!(named(&three.breaks), expected);
    assert_eq!((three.stopped, three.place.next()), (Stopped::End, 8101));
}

#[test]
fn breaks_beyond_a_hundred_come_with_the_next_calls_and_none_twice() {
    let folder = stored(&vec![bare(); 600]);
    drop(tamper(
        &folder,
        &format!("{ALTER} % 2 = 0 AND sequence <= 500"),
    ));
    let reader = read(&folder);
    let (mut place, mut found) = (ChainPlace::BEGINNING, Vec::new());
    for (count, stopped, next) in [
        (100, Stopped::Breaks, 201),
        (100, Stopped::Breaks, 401),
        (50, Stopped::End, 601),
    ] {
        let checked = walk(&reader, place, 1, || false);
        assert_eq!((checked.breaks.len(), checked.stopped), (count, stopped));
        place = checked.place;
        assert_eq!(place.next(), next);
        found.extend(checked.breaks.iter().map(|it| it.first));
    }
    assert_eq!(found, (1..=250).map(|it| 2 * it).collect::<Vec<_>>());
}

/// The numbers of a range are not counted, and the call does not end inside one either.
#[test]
fn the_hundredth_break_is_given_whole() {
    let folder = stored(&vec![bare(); 400]);
    let does = format!("{ALTER} < 100; {GARBLE} BETWEEN 200 AND 350; {ALTER} = 400");
    drop(tamper(&folder, &does));
    let reader = read(&folder);
    let checked = walk(&reader, ChainPlace::BEGINNING, 1, || false);
    assert_eq!(
        (checked.breaks.len(), checked.stopped),
        (100, Stopped::Breaks)
    );
    let last = named(&checked.breaks[99..]);
    assert_eq!(last, [(200, Some(350), Damage::Unreadable)]);
    // It counts as one like any other, so nothing after it was looked at.
    assert_eq!(checked.place.next(), 351);
    let checked = walk(&reader, checked.place, 1, || false);
    assert_eq!(named(&checked.breaks), one(400, Damage::Altered));
}

/// The two that are found at the end belong together. When there is room for one, both are left to the next call.
#[test]
fn what_is_found_at_the_end_is_given_once_when_the_call_is_full() {
    let whole = stored(&vec![bare(); 120]);
    let too_high = 1_i64 << 60;
    for altered in 97..=101 {
        let folder = whole.as_after_a_kill();
        let does = format!(
            "{ALTER} <= {altered}; UPDATE base_journal SET sequence = {too_high} WHERE sequence = 120; \
             INSERT INTO base_journal_subject VALUES (130, 'x', 'point')"
        );
        drop(tamper(&folder, &does));
        let reader = read(&folder);
        let counts = |place| {
            let checked = walk(&reader, place, 1, || false);
            (checked.breaks.len(), checked.stopped, checked.place)
        };
        let (count, stopped, place) = counts(ChainPlace::BEGINNING);
        if altered <= 98 {
            assert_eq!((count, stopped), (altered + 2, Stopped::End));
        } else {
            assert_eq!((count, stopped), (altered.min(100), Stopped::Breaks));
            let (count, stopped, _) = counts(place);
            assert_eq!(
                (count, stopped),
                (altered - altered.min(100) + 2, Stopped::End)
            );
        }
        let expected = [
            (120, None, Damage::WithoutEntry),
            (too_high, None, Damage::Unreadable),
        ];
        let (breaks, _) = in_calls(&reader, 1, || false);
        assert_eq!(named(&breaks[altered..]), expected, "{altered}");
    }
}

/// The time that passes for each step of SQLite, so that it is up somewhere, also between two breaks or inside of one.
#[test]
fn the_time_is_looked_at_after_each_number_and_one_is_looked_at_in_any_time() {
    let folder = a_hundred();
    drop(tamper(&folder, &format!("{GARBLE} BETWEEN 20 AND 70")));
    let (simulated, _) = stamps();
    let clock = simulated.clock();
    let reader = read(&folder);
    let mut place = ChainPlace::BEGINNING;
    // With no time at all each number takes a call, and one more is taken by the end of the break and of the journal.
    for next in (2..=71).chain(71..=101) {
        let checked = check_chain(&reader, place, Duration::ZERO, &clock);
        assert_eq!(
            (checked.place.next(), checked.stopped),
            (next, Stopped::Time)
        );
        place = checked.place;
    }
    let checked = check_chain(&reader, place, Duration::ZERO, &clock);
    assert_eq!((checked.place, checked.stopped), (place, Stopped::End));

    let mut reader = read(&folder);
    let passes = move || {
        simulated.advance(Duration::from_micros(1));
        // Nobody asks what time of day it is.
        simulated.set_civil(UNIX_EPOCH);
        false
    };
    reader
        .connection()
        .progress_handler(1, Some(passes))
        .unwrap();
    let started = clock.now().monotonic();
    let checked = check_chain(&reader, ChainPlace::BEGINNING, SECOND, &clock);
    assert_eq!(checked.stopped, Stopped::End);
    let whole = clock.now().monotonic().checked_duration_since(started);
    let half = whole.unwrap() / 2;
    let checked = check_chain(&reader, ChainPlace::BEGINNING, half, &clock);
    assert_eq!(checked.stopped, Stopped::Time);
    assert!(
        (21..=70).contains(&checked.place.next()),
        "{:?}",
        checked.place
    );
}

/// The place at the end is that of the next entry, and has the hash of the last one.
#[test]
fn a_call_from_the_end_looks_at_what_was_appended_since() {
    let folder = five();
    let (_store, mut writer) = open(&folder);
    let reader = read(&folder);
    let at_the_end = check_by(&reader);
    let again = walk(&reader, at_the_end.place, 1, || false);
    assert_eq!((again.breaks, again.reached), (vec![], None));
    assert_eq!(
        (again.place, again.stopped),
        (at_the_end.place, Stopped::End)
    );
    for _ in 0..3 {
        writer.change(|change| append(change, &full())).unwrap();
    }
    let checked = walk(&reader, at_the_end.place, 1, || false);
    assert_eq!((&*checked.breaks, reached(&checked)), (&[][..], Some(8)));
    // Somebody has altered the last one of before since, and gave it a right hash.
    rewrite(&folder, 5, "subject_kind", "boiler");
    let checked = walk(&reader, at_the_end.place, 1, || false);
    assert_eq!(checked.breaks, []);
    assert_eq!(named(&check_by(&reader).breaks), one(6, Damage::NotNext));
    // Or the next one follows another than the one that was looked at.
    rewrite(&folder, 6, "previous_hash", [7; 32]);
    let checked = walk(&reader, at_the_end.place, 1, || false);
    let hashes = checked.breaks[0].hashes.unwrap();
    assert_eq!(named(&checked.breaks), one(6, Damage::NotNext));
    assert_eq!(hashes.before, at_the_end.reached.map(|head| head.hash));
}

/// Another thread appends for as long as the checks go on.
#[test]
fn entries_that_are_appended_meanwhile_are_no_break() {
    let folder = stored(&[full()]);
    let (_store, mut writer) = open(&folder);
    let reader = read(&folder);
    let mut place = ChainPlace::BEGINNING;
    std::thread::scope(|scope| {
        let appends = scope.spawn(move || {
            for _ in 0..300 {
                writer.change(|change| append(change, &full())).unwrap();
            }
        });
        let mut is_last = false;
        loop {
            let from_the_beginning = check_by(&reader);
            let on = walk(&reader, place, 1, || false);
            for checked in [&from_the_beginning, &on] {
                assert_eq!(
                    (&*checked.breaks, &checked.stopped),
                    (&[][..], &Stopped::End)
                );
            }
            place = on.place;
            if is_last {
                break;
            }
            is_last = appends.is_finished();
        }
    });
    assert_eq!(place.next(), 302);
}
