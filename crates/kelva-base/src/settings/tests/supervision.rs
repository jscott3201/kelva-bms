//! The figures of a service, held against each other.

use super::*;

/// "Rules over several settings" of the note. They are no function yet, because nobody can set another value (AIO-1272).
#[test]
fn the_defaults_keep_the_rules_over_several_settings() {
    let ceiling = SERVICE_BACK_OFF_CEILING.default();
    assert!(SERVICE_BACK_OFF_FIRST.default() <= ceiling);
    // Three looks of the supervisor, for the end, the next start and its result.
    let a_failure = SERVICE_STALL_LIMIT.default() + Duration::from_secs(3);
    let restarts = SERVICE_RESTART_COUNT.default();
    let until_it_is_parked = restarts * a_failure + (restarts - 1) * ceiling;
    assert_eq!(until_it_is_parked, Duration::from_secs(219));
    assert!(until_it_is_parked < SERVICE_RESTART_WINDOW.default());
}

/// Otherwise somebody could choose a value with which a service that is well is started again and again.
#[cfg(feature = "store")]
#[test]
fn no_stall_limit_is_as_short_as_the_silence_of_a_service_that_waits_for_a_busy_store() {
    use crate::store::{BUSY_TIMEOUT, SERVICE_LIMIT};
    use crate::supervision::ROUND;

    let ValueType::Duration(limit) = SERVICE_STALL_LIMIT.declaration().value else {
        panic!("it is a duration");
    };
    // SQLite waits a little longer than it is told to.
    let a_try = BUSY_TIMEOUT + Duration::from_millis(300) + SERVICE_LIMIT;
    assert_eq!(a_try + ROUND, Duration::from_millis(9_300));
    let of_the_parts = limit.narrower.iter().map(|it| it.lowest);
    for lowest in of_the_parts.chain([limit.lowest]) {
        assert!(lowest > a_try + ROUND, "{lowest:?}");
    }
}

#[test]
fn the_specification_of_a_service_has_the_figures_of_the_register() {
    use crate::supervision::{BackOff, ChildSpec, RestartLimit};

    let spec = ChildSpec::service(Duration::from_secs(1));
    let restart_limit = RestartLimit {
        restarts: SERVICE_RESTART_COUNT.default(),
        window: SERVICE_RESTART_WINDOW.default(),
    };
    let back_off = BackOff {
        first: SERVICE_BACK_OFF_FIRST.default(),
        longest: SERVICE_BACK_OFF_CEILING.default(),
    };
    assert_eq!(
        (spec.restart_limit, spec.back_off),
        (Some(restart_limit), back_off)
    );
    assert_eq!(spec.stall_limit, SERVICE_STALL_LIMIT.default());
}
