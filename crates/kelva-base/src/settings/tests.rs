//! What the register declares, what it refuses, and the rules that every row of it keeps.

mod checking;
mod listed;
mod rules;
mod supervision;

use std::time::Duration;

use super::*;

/// A setting that no rule has anything against. The tests change one thing of it at a time.
const DOORS: Declaration = Declaration {
    key: "example.doors",
    value: ValueType::Count(COUNT),
    unit: None,
    safer_direction: SaferDirection::None,
    widens_remote_reach: false,
    always_an_authority_change: false,
    scopes: &[Scope::Node, Scope::Part],
    personal: false,
    group: Group::SupervisionAndResources,
    changed: Changed::Operated,
    takes_effect: TakesEffect::AtOnce,
    owning_note: "docs/design/settings-and-rights.md",
};

const COUNT: Figure<Count> = Figure {
    default: 5,
    lowest: 3,
    highest: 9,
    fixed_floor: None,
    narrower: &[],
};

const TIGHTER: Narrower<Count> = Narrower {
    part: "loader",
    lowest: 4,
    highest: 7,
    reason: "It has fewer doors.",
};

/// What the node ships with, as a value that somebody could set.
fn shipped(declared: &Declaration) -> Value<'static> {
    match declared.value {
        ValueType::Duration(it) => it.default.into(),
        ValueType::Count(it) => u64::from(it.default).into(),
        ValueType::Text(it) => Value::Text(it.default),
    }
}

/// A pull request that adds a setting adds it here. A key is never taken for another setting, and a default is that of the
/// note.
#[test]
fn these_are_the_settings_with_their_defaults_and_each_is_found_by_its_key_and_by_no_other() {
    let found: Vec<_> = ALL.iter().map(|it| (it.key, shipped(it))).collect();
    let seconds = |it| Value::Duration(Duration::from_secs(it));
    let expected = [
        ("supervision.service.restart_count", Value::Count(3)),
        ("supervision.service.restart_window", seconds(600)),
        ("supervision.service.back_off_first", seconds(1)),
        ("supervision.service.back_off_ceiling", seconds(60)),
        ("supervision.service.stall_limit", seconds(30)),
        ("runtime.warming_limit", seconds(300)),
        ("site.time_zone", Value::Text("Etc/UTC")),
    ];
    assert_eq!(found, expected);
    for declared in ALL {
        assert_eq!(by_key(declared.key), Ok(*declared));
        let upper = declared.key.to_uppercase();
        for other in [&upper, &format!("{} ", declared.key), &declared.key[1..]] {
            assert_eq!(by_key(other), Err(Refused::Unknown), "{other:?}");
        }
    }
    assert_eq!(by_key(""), Err(Refused::Unknown));
}

/// Code reads a setting by its name, and gets what is declared.
#[test]
fn a_reader_gets_the_default_and_the_key_of_the_declaration() {
    fn holds<V: Copy>(setting: Setting<V>, read: impl Fn(V) -> Value<'static>) {
        let declared = setting.declaration();
        assert_eq!(
            (setting.key(), read(setting.default())),
            (declared.key, shipped(declared))
        );
        assert!(ALL.contains(&declared));
    }
    holds(SERVICE_RESTART_COUNT, |it| Value::Count(it.into()));
    holds(SITE_TIME_ZONE, Value::Text);
    for setting in [
        SERVICE_RESTART_WINDOW,
        SERVICE_BACK_OFF_FIRST,
        SERVICE_BACK_OFF_CEILING,
        SERVICE_STALL_LIMIT,
        RUNTIME_WARMING_LIMIT,
    ] {
        holds(setting, Value::Duration);
    }
}

/// The notes say so in words: `supervision-recovery.md`, "Settings", for the first five, and `settings-and-rights.md` for
/// the others. That a zone counts at once is in `units-locale-time.md`, "Zone rules", and `configuration-identity.md` has
/// each part of the node take a new site revision while it runs ("Apply").
#[test]
fn who_may_change_a_setting_and_when_that_counts_is_as_the_notes_have_it() {
    use {Changed::*, TakesEffect::*};
    let of = |it: &Declaration| {
        let marks = (
            it.always_an_authority_change,
            it.widens_remote_reach,
            it.personal,
        );
        (
            it.group,
            it.safer_direction,
            it.changed,
            it.takes_effect,
            marks,
            it.owning_note,
        )
    };
    let (box_settings, others) = ALL.split_at(5);
    for declared in box_settings {
        assert!(declared.key.starts_with("supervision.service."));
        let expected = (
            Group::SupervisionAndResources,
            SaferDirection::None,
            Operated,
            AtOnce,
            (false, false, false),
            "docs/design/supervision-recovery.md",
        );
        assert_eq!(of(declared), expected, "{}", declared.key);
    }
    let others: Vec<_> = others.iter().map(|it| of(it)).collect();
    let warming = (
        Group::RuntimeAndSequences,
        SaferDirection::Lower,
        Configured,
        AtTheNextStartOfTheInstance,
        (false, false, false),
        "docs/design/runtime-host.md",
    );
    let zone = (
        Group::DisplayAndLocale,
        SaferDirection::None,
        Configured,
        AtOnce,
        (true, false, false),
        "docs/design/units-locale-time.md",
    );
    assert_eq!(others, [warming, zone]);
}

/// The table "Settings groups and who changes them" of the note, and "Safety groups" there.
#[test]
fn there_are_twenty_groups_and_eight_of_them_are_safety_groups() {
    let names = |is_one: bool| {
        let groups = Group::ALL
            .iter()
            .filter(move |it| it.is_a_safety_group() == is_one);
        groups.map(|it| it.name()).collect::<Vec<_>>()
    };
    let safety_groups = [
        "Command and safety",
        "Device actions",
        "Access and sessions",
        "Remote access",
        "Supervision and resources",
        "Certificates and cryptography",
        "Platform",
        "AI and agents",
    ];
    assert_eq!(names(true), safety_groups);
    let others = [
        "Display and locale",
        "Collection",
        "Runtime and sequences",
        "Alarm philosophy",
        "Alarm operations",
        "Notifications",
        "Faults",
        "History",
        "Energy",
        "Commissioning",
        "Diagnostics",
        "Integration",
    ];
    assert_eq!(names(false), others);
}
