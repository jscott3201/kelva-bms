//! What an entry says, as the journal gives it back.

use kelva_base::clock::Clock;
use kelva_base::journal::LONGEST_BODY;
use kelva_drivers::contract::{DeviceIdentity, Failure, FailureKind, LastError, Replacement};
use serde_json::json;

use super::super::entries::{
    DeviceEvidence, Evidence, HealthChanged, NetworkEvidence, Reason, utc_us,
};
use super::*;

/// The words of a device that wants to break a line, to hide something and to fill the store.
fn hostile() -> String {
    format!("no\nanswer\u{202e}{}", "\"\\".repeat(10_000))
}

fn in_trouble(clock: &Clock) -> DeviceHealth {
    let at = clock.now();
    DeviceHealth {
        last_error: Some(LastError {
            at,
            text: hostile(),
        }),
        last_replacement: Some(Replacement {
            at,
            by: Some(DeviceIdentity::Bacnet(77)),
        }),
        ..device(0, at)
    }
}

fn is_clean(text: &Json) {
    let text = text.as_str().unwrap();
    assert!(
        text.starts_with("no\u{fffd}answer\u{fffd}\"\\\"\\"),
        "{text}"
    );
    assert_eq!(text.len(), 256);
}

#[test]
fn the_words_of_a_device_or_of_the_system_are_cleaned_and_cut_and_the_longest_entry_fits() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + MINUTE).clock();
    let evidence = DeviceEvidence::of(
        &in_trouble(&clock),
        DeviceTold::Online,
        DeviceTold::Replaced,
    );
    let body = HealthChanged {
        before: DeviceTold::BackUnconfirmed,
        after: DeviceTold::BackUnconfirmed,
        since_utc_us: i64::MIN,
        changes: u64::MAX,
        reason: Some(Reason::NoLongerInTheSite),
        evidence,
    };
    let text = serde_json::to_string(&body).unwrap();
    assert!(text.len() < LONGEST_BODY / 16, "{}", text.len());
    let body = json!(body);
    is_clean(&body["last_error"]["text"]);
    assert_eq!(body["last_error"]["at_utc_us"], 60_000_000);

    let mut network = network(0, clock.now());
    for (kind, word) in [
        (FailureKind::Link, "link"),
        (FailureKind::Panicked, "panicked"),
    ] {
        let (at, text) = (clock.now(), hostile());
        network.last_failure = Some(Failure { at, kind, text });
        let evidence = NetworkEvidence::of(&network, NetworkTold::Up, NetworkTold::Down);
        let failure = &json!(evidence)["last_failure"];
        is_clean(&failure["text"]);
        assert_eq!(failure["kind"], word);
        assert_eq!(failure["at_utc_us"], 60_000_000);
    }
}

/// The driver never forgets that there was one.
#[test]
fn the_other_device_is_in_an_entry_that_is_about_it_and_in_no_later_one() {
    use DeviceTold::{Offline, Online, Replaced};
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + MINUTE).clock();
    let mut health = in_trouble(&clock);
    let seen = json!({"at_utc_us": 60_000_000, "bacnet_instance": 77});
    for (before, after, expected) in [
        (Online, Replaced, &seen),
        (Replaced, Offline, &seen),
        (Offline, Online, &Json::Null),
        (Online, Offline, &Json::Null),
    ] {
        let evidence = json!(DeviceEvidence::of(&health, before, after));
        assert_eq!(evidence["other_device"], *expected, "{before:?} {after:?}");
    }
    // It has not said its name yet.
    health.last_replacement.as_mut().unwrap().by = None;
    let evidence = json!(DeviceEvidence::of(&health, Online, Replaced));
    assert_eq!(evidence["other_device"]["bacnet_instance"], Json::Null);
    assert_eq!(evidence["other_device"]["at_utc_us"], 60_000_000);
}

#[test]
fn a_time_of_day_is_in_microseconds_also_from_before_1970() {
    let second = 1_000_000;
    for (civil, expected) in [
        (UNIX_EPOCH, 0),
        (UNIX_EPOCH + SECOND, second),
        (UNIX_EPOCH - SECOND, -second),
    ] {
        assert_eq!(
            utc_us(SimulatedClock::starting_at(civil).clock().now()),
            expected
        );
    }
}
