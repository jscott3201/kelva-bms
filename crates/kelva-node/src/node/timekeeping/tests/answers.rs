//! What the kernel answers counts for the clock that is read after it, and for no other.

use super::*;

/// How a clock is set before anybody can read it.
#[derive(Clone, Copy, Debug)]
enum At {
    ALaterLook,
    /// The chip agrees, and so it does with the clock that was set.
    TheFirstLookOfABoot,
    /// The same, and the kernel has said no.
    TheLookAtTheChip,
    TheFirstLookOfTheNextProcess,
}

#[test]
fn a_clock_that_is_set_by_hand_right_after_the_answer_of_the_kernel_is_not_trusted() {
    for at in [
        At::ALaterLook,
        At::TheFirstLookOfABoot,
        At::TheLookAtTheChip,
        At::TheFirstLookOfTheNextProcess,
    ] {
        let site = Site::new();
        site.chip_is_ahead(0);
        site.system.says(!matches!(at, At::TheLookAtTheChip));
        let earlier = match at {
            At::TheFirstLookOfABoot | At::TheLookAtTheChip => None,
            At::ALaterLook | At::TheFirstLookOfTheNextProcess => Some(site.start("first")),
        };
        let (clock, system) = (site.clock.clone(), site.system.clone());
        site.system.after_an_answer(move || {
            set_by(&clock, 600);
            system.says(false);
        });
        let mut node = match (at, earlier) {
            (At::ALaterLook, Some(mut node)) => {
                node.look_after(SECOND);
                node
            }
            _ => site.begin("first"),
        };
        for time in [Duration::ZERO, SECOND, MINUTE, 6 * 24 * HOUR] {
            assert_eq!(node.reason(), TrustReason::Stepped, "{at:?} {time:?}");
            node.look_after(time);
        }
        assert_eq!(site.bodies(STEPPED).len(), 1, "{at:?}");
        drop(node);
        assert_eq!(site.start("first").reason(), TrustReason::Stepped, "{at:?}");
    }
}

/// The time service sets the clock and says so, all between the question and the reading.
#[test]
fn a_first_synchronisation_right_after_the_answer_of_the_kernel_is_found_with_its_step() {
    let site = Site::new();
    let mut node = site.start("first");
    let (clock, system) = (site.clock.clone(), site.system.clone());
    site.system.after_an_answer(move || {
        set_by(&clock, 600);
        system.says(true);
    });
    node.look_after(SECOND);
    assert_eq!(node.reason(), TrustReason::Synchronised);
    assert_eq!(site.bodies(STEPPED)[0]["reason"], "first_synchronisation");
}

#[test]
fn a_kernel_that_says_how_far_off_the_clock_can_be_is_heard() {
    for (error, expected) in [
        (5 * SECOND, TrustReason::Synchronised),
        (5001 * SECOND / 1000, TrustReason::ErrorTooLarge),
    ] {
        let site = Site::new();
        site.system.says_within(true, error);
        assert_eq!(site.start("first").reason(), expected);
    }
}

#[test]
fn the_date_of_the_build_is_the_number_of_seconds_that_the_build_was_given() {
    assert_eq!(seconds("1766448000"), 1_766_448_000);
    assert!(std::panic::catch_unwind(|| seconds("today")).is_err());
}

/// The guide tells people to wait for the line, and a new process may find nothing new.
#[test]
fn each_process_says_how_the_clock_stands_and_only_a_change_has_an_entry() {
    for (is_synchronised, line) in [
        (true, "INFO the clock is trusted before=\"synchronised\""),
        (
            false,
            "WARN the clock is not trusted before=\"no_battery_backed_clock\"",
        ),
    ] {
        let site = Site::new();
        site.system.says(is_synchronised);
        let mut node = site.start("first");
        node.look_after(2 * MINUTE);
        node.look_after(MINUTE);
        let entries = site.bodies(CHANGED).len();
        drop(node);
        let log = Log::new();
        let mut node = site.start("first");
        node.look_after(HOUR);
        assert_eq!(log.with("the clock is").len(), 1);
        assert_eq!(log.with(line).len(), 1);
        assert_eq!(site.bodies(CHANGED).len(), entries);
    }
}
