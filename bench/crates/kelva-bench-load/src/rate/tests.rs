//! The two halves of the rule, on both sides of the mean where they are the same.

use super::holds;

/// Asserts that `most` changes more or less than `configured` hold, and one change further does not.
fn holds_up_to(configured: u64, most: u64) {
    let mean = configured as f64;
    for (made, does) in [
        (configured, true),
        (configured - most, true),
        (configured + most, true),
        (configured - most - 1, false),
        (configured + most + 1, false),
    ] {
        assert_eq!(holds(mean, made), does, "{made} of {configured}");
    }
}

#[test]
fn few_changes_have_three_standard_deviations_and_many_have_five_percent() {
    // 3 standard deviations of 900 are 90, and 5 % are 45.
    holds_up_to(900, 90);
    // The two are the same here: 180.
    holds_up_to(3_600, 180);
    // 5 % of 14,400 are 720, and 3 standard deviations are 360.
    holds_up_to(14_400, 720);
}

#[test]
fn a_class_that_never_changed_holds_only_where_none_was_likely() {
    assert!(holds(0.0, 0) && !holds(0.0, 1));
    assert!(holds(9.0, 0));
    assert!(!holds(9.1, 0));
}
