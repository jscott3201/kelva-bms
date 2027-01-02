#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::time::Duration;

use super::*;
use crate::contract::{BacnetError, ProtocolError};

const REFUSED: Outcome = Outcome::Refused(ProtocolError::Bacnet(BacnetError::Reject(9)));

/// A moment from which the others here are counted in seconds.
fn origin() -> Instant {
    Instant::now()
}

fn seconds(number: u64) -> Duration {
    Duration::from_secs(number)
}

#[test]
fn each_ending_has_its_word_and_an_abandoned_request_leaves_the_last_one_as_it_was() {
    for (outcome, word) in [
        (Outcome::Answered, Some(Word::Answered)),
        (Outcome::Unreadable, Some(Word::Answered)),
        (REFUSED, Some(Word::Refused)),
        (Outcome::NoAnswer, Some(Word::NoAnswer)),
        (Outcome::NoRoute, Some(Word::NoAnswer)),
        (Outcome::Other, Some(Word::NoAnswer)),
        (Outcome::NotSent, Some(Word::NeverLeft)),
        (Outcome::LinkFailed, Some(Word::NeverLeft)),
        (Outcome::Abandoned, None),
        // No request to a device ends so.
        (Outcome::Sent, None),
        (Outcome::AnsweredInPart { problems: 1 }, None),
        (Outcome::WrongDevice, None),
        (Outcome::Withheld, None),
    ] {
        for before in [Outcome::Answered, Outcome::NoAnswer] {
            let (signs, start) = (Signs::new(), origin());
            assert_eq!(signs.last(), None);
            signs.note(start, before, true);
            let first = signs.last();
            let at = start + seconds(1);
            signs.note(at, outcome, false);
            let told = word.map(|word| Told {
                at,
                word,
                reads_one: false,
            });
            assert_eq!(signs.last(), told.or(first), "{outcome:?}");
        }
    }
}

#[test]
fn an_answer_or_a_refusal_ends_the_row_of_silence_and_nothing_else_does() {
    let silent = [Outcome::NoAnswer, Outcome::NoRoute, Outcome::Other];
    for (outcome, left) in [
        (Outcome::Answered, 0),
        (Outcome::Unreadable, 0),
        (REFUSED, 0),
        (Outcome::NotSent, 3),
        (Outcome::LinkFailed, 3),
        (Outcome::Abandoned, 3),
    ] {
        let (signs, start) = (Signs::new(), origin());
        signs.note(start, Outcome::Answered, false);
        let heard = signs.last_but_silence();
        for (number, outcome) in (1..).zip(silent) {
            signs.note(start + seconds(number), outcome, false);
        }
        let row = Unanswered {
            in_a_row: 3,
            last: Some(start + seconds(3)),
        };
        assert_eq!(signs.unanswered(), row);
        assert_eq!(signs.last_but_silence(), heard, "silence changes it");

        signs.note(start + seconds(4), outcome, false);
        let expected = if left == 0 {
            Unanswered::default()
        } else {
            row
        };
        assert_eq!(signs.unanswered(), expected, "{outcome:?}");
        let at = signs.last_but_silence().map(|told| told.at);
        let is_abandoned = outcome == Outcome::Abandoned;
        let heard_at = start + seconds(if is_abandoned { 0 } else { 4 });
        assert_eq!(at, Some(heard_at), "{outcome:?}");

        // One more goes on from there.
        signs.note(start + seconds(5), Outcome::NoAnswer, false);
        assert_eq!(signs.unanswered().in_a_row, left + 1, "{outcome:?}");
    }
}

#[test]
fn the_first_answer_after_a_time_is_found_whatever_came_before_it() {
    let (signs, start) = (Signs::new(), origin());
    let ends = [
        (1, Outcome::Answered, true),
        (2, Outcome::NoAnswer, false),
        (3, REFUSED, false),
        (4, Outcome::Abandoned, false),
        (5, Outcome::Unreadable, false),
        (6, Outcome::Answered, true),
    ];
    for (second, outcome, reads_one) in ends {
        signs.note(start + seconds(second), outcome, reads_one);
    }
    let first_after = |second| {
        let told = signs.first_answered_after(start + seconds(second));
        told.map(|told| (told.at - start, told.reads_one))
    };
    assert_eq!(first_after(0), Some((seconds(1), true)));
    // One that ended at that very time is not after it.
    assert_eq!(first_after(1), Some((seconds(5), false)));
    assert_eq!(first_after(5), Some((seconds(6), true)));
    assert_eq!(first_after(6), None);
    signs.throw_away(start + seconds(5));
    assert_eq!(first_after(0), Some((seconds(6), true)));
    assert_eq!(signs.last().unwrap().at, start + seconds(6));
}

#[test]
fn a_full_list_says_so_once_and_takes_new_requests_again_after_some_were_thrown_away() {
    let (signs, start) = (Signs::new(), origin());
    let most = MOST_KEPT as u64;
    let note = |second| signs.note(start + seconds(second), Outcome::Answered, false);
    let first_after = |second| signs.first_answered_after(start + seconds(second));
    (1..=most).for_each(note);
    assert!(!signs.has_overflowed(), "every one of them is kept");
    (most + 1..=most + 3).for_each(note);
    assert!(signs.has_overflowed());
    assert!(!signs.has_overflowed(), "it was said");
    note(most + 4);
    assert!(!signs.has_overflowed(), "it was said");
    assert_eq!(first_after(most), None);
    // What is not in the list still counts for the rest.
    assert_eq!(signs.last().unwrap().at, start + seconds(most + 4));

    // Nothing is that old, so there is no room yet.
    signs.throw_away(start);
    note(most + 5);
    assert_eq!((first_after(most), signs.has_overflowed()), (None, false));

    signs.throw_away(start + seconds(1));
    note(most + 6);
    assert_eq!(first_after(most).unwrap().at, start + seconds(most + 6));
    assert!(!signs.has_overflowed());
    note(most + 7);
    // Throwing some away does not hide that one was lost before.
    signs.throw_away(start + seconds(most + 7));
    assert!(signs.has_overflowed());
}
