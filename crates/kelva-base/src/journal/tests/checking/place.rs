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
    let open = |first, how, tried| OpenBreak { first, how, tried };
    let missing = |first, tried| open(first, Damage::Missing, tried);
    for next in [i64::MIN, -1, 0, highest + 2, i64::MAX] {
        let refused = ChainPlace::new(next, Before::Break);
        assert_eq!(refused, Err(NotAPlace::Number(next)));
    }
    let of_another = Before::Entry(Digest::of(b"one"));
    for before in [Before::Break, of_another, Before::OpenBreak(missing(1, 0))] {
        assert_eq!(ChainPlace::new(1, before), Err(NotAPlace::Beginning));
    }
    // It begins at the next number or after it, or at no entry, or has tried more than there are.
    for open in [
        missing(5, 0),
        missing(6, 0),
        missing(0, 0),
        missing(-3, 0),
        missing(3, 3),
    ] {
        let refused = ChainPlace::new(5, Before::OpenBreak(open));
        assert_eq!(refused, Err(NotAPlace::OpenBreak(open)));
    }
    for how in [Damage::Altered, Damage::NotNext, Damage::WithoutEntry] {
        let refused = ChainPlace::new(5, Before::OpenBreak(open(3, how, 0)));
        assert_eq!(refused, Err(NotAPlace::Damage(how)));
    }
}

#[test]
fn a_refused_place_says_why() {
    let (first, how, tried) = (3, Damage::Missing, 9);
    for (why, says) in [
        (NotAPlace::Number(0), "no entry can have the number 0"),
        (NotAPlace::Beginning, "nothing comes before the first entry"),
        (
            NotAPlace::Damage(Damage::Altered),
            "a break of the kind Altered does not stay open",
        ),
        (
            NotAPlace::OpenBreak(OpenBreak { first, how, tried }),
            "the place is not inside a break from 3 on of which 9 numbers were tried",
        ),
    ] {
        assert_eq!(why.to_string(), says);
    }
}
