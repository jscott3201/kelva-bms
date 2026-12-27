//! That a place can be kept and put together again, and that nothing else is taken for one.

use super::*;

#[test]
fn a_place_that_was_taken_apart_is_put_together_again() {
    let open = |first, how, tried| Before::OpenBreak(OpenBreak { first, how, tried });
    let highest = 1 << 52;
    for (next, before) in [
        (1, ChainPlace::BEGINNING.before()),
        (2, Before::Entry(Digest::of(b"one"))),
        (2, Before::Break),
        (2, open(1, Damage::Missing, 0)),
        (9, open(2, Damage::Unreadable, 7)),
        (highest + 1, Before::Break),
    ] {
        let place = ChainPlace::new(next, before).unwrap();
        assert_eq!((place.next(), place.before()), (next, before));
    }
    let beginning = ChainPlace::BEGINNING;
    let again = ChainPlace::new(beginning.next(), beginning.before());
    assert_eq!(again, Ok(beginning));
}

#[test]
fn what_no_check_gives_is_no_place() {
    let highest = 1 << 52;
    let open = |first, how, tried| Before::OpenBreak(OpenBreak { first, how, tried });
    let missing = |first, tried| open(first, Damage::Missing, tried);
    let no_numbers = [i64::MIN, -1, 0, highest + 2, i64::MAX];
    let no_numbers = no_numbers.map(|next| (next, Before::Break));
    let of_another = Before::Entry(Digest::of(b"one"));
    let no_beginnings = [Before::Break, of_another, missing(1, 0)].map(|before| (1, before));
    // It begins at the next number or after it, or at no entry, or has tried more than there are, or is of one entry.
    let not_open = [
        missing(5, 0),
        missing(6, 0),
        missing(0, 0),
        missing(-3, 0),
        missing(3, 3),
        open(3, Damage::Altered, 0),
        open(3, Damage::NotNext, 0),
        open(3, Damage::WithoutEntry, 0),
    ];
    let not_open = not_open.map(|before| (5, before));
    for (next, before) in [&no_numbers[..], &no_beginnings, &not_open].concat() {
        let refused = ChainPlace::new(next, before).unwrap_err();
        assert_eq!(refused, NotAPlace { next, before });
    }
    let refused = ChainPlace::new(0, Before::Break).unwrap_err();
    let says = "no check stops at the entry 0 with Break before it";
    assert_eq!(refused.to_string(), says);
}
