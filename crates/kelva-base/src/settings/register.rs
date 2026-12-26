//! The settings register: the one table of settings.

use std::time::Duration;

use super::{
    Changed, Characters, Count, Declaration, Figure, Group, Narrower, SaferDirection, Scope,
    Setting, TakesEffect, Text, ValueType, Wording,
};

/// Builds the [settings](Setting) and the list of their declarations from one table, so that none can be left out. A field
/// that a row does not have does not compile.
macro_rules! register {
    ($(
        $(#[$doc:meta])+
        $setting:ident: $type:ident($value:expr) { $($field:ident: $is:expr,)+ }
    )+) => {
        $(
            $(#[$doc])+
            pub const $setting: Setting<$type> = Setting {
                declaration: &Declaration { value: ValueType::$type($value), $($field: $is,)+ },
                default: $value.default,
            };
        )+

        /// The declaration of every setting, in the register's order.
        pub const ALL: &[&Declaration] = &[$($setting.declaration),+];
    };
}

const SUPERVISION: &str = "docs/design/supervision-recovery.md";
const RUNTIME: &str = "docs/design/runtime-host.md";
const UNITS_LOCALE_TIME: &str = "docs/design/units-locale-time.md";

/// The longest name of a time zone that is taken. The longest one of release 2026f has 32 characters.
pub(crate) const LONGEST_ZONE_NAME: usize = 64;

const fn seconds(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

const fn minutes(minutes: u64) -> Duration {
    seconds(60 * minutes)
}

register! {
    // How a service is supervised (AIO-537). A key is never used again, also when its setting is gone.

    /// How often a service may be started again within the [window](SERVICE_RESTART_WINDOW). The next failure parks it.
    ///
    /// The API is never parked. A person is told when it has failed more often than this. A count or a window for that part
    /// alone has no reader yet: the supervisor takes the figures of the whole node for it until AIO-553.
    SERVICE_RESTART_COUNT: Count(Figure {
        default: 3,
        lowest: 1,
        highest: 20,
        fixed_floor: None,
        narrower: &[],
    }) {
        key: "supervision.service.restart_count",
        unit: None,
        safer_direction: SaferDirection::None,
        widens_remote_reach: false,
        always_an_authority_change: false,
        scopes: &[Scope::Node, Scope::Part],
        personal: false,
        group: Group::SupervisionAndResources,
        changed: Changed::Operated,
        takes_effect: TakesEffect::AtOnce,
        owning_note: SUPERVISION,
    }

    /// The span in which the restarts of a service count. After one without a restart its wait begins with the
    /// [first](SERVICE_BACK_OFF_FIRST) again.
    SERVICE_RESTART_WINDOW: Duration(Figure {
        default: minutes(10),
        lowest: minutes(1),
        highest: minutes(120),
        fixed_floor: None,
        narrower: &[],
    }) {
        key: "supervision.service.restart_window",
        unit: None,
        safer_direction: SaferDirection::None,
        widens_remote_reach: false,
        always_an_authority_change: false,
        scopes: &[Scope::Node, Scope::Part],
        personal: false,
        group: Group::SupervisionAndResources,
        changed: Changed::Operated,
        takes_effect: TakesEffect::AtOnce,
        owning_note: SUPERVISION,
    }

    /// The wait before a service that failed is started again for the first time. It doubles each time.
    SERVICE_BACK_OFF_FIRST: Duration(Figure {
        default: seconds(1),
        lowest: Duration::from_millis(100),
        highest: seconds(30),
        fixed_floor: None,
        narrower: &[],
    }) {
        key: "supervision.service.back_off_first",
        unit: None,
        safer_direction: SaferDirection::None,
        widens_remote_reach: false,
        always_an_authority_change: false,
        scopes: &[Scope::Node, Scope::Part],
        personal: false,
        group: Group::SupervisionAndResources,
        changed: Changed::Operated,
        takes_effect: TakesEffect::AtOnce,
        owning_note: SUPERVISION,
    }

    /// The longest that the wait before a restart of a service gets.
    SERVICE_BACK_OFF_CEILING: Duration(Figure {
        default: seconds(60),
        lowest: seconds(1),
        highest: seconds(900),
        fixed_floor: None,
        narrower: &[Narrower {
            part: "api",
            lowest: seconds(1),
            highest: seconds(60),
            reason: "Without the API nobody can see a point, release an override or trip a stop switch, so it never \
                     stays away for longer.",
        }],
    }) {
        key: "supervision.service.back_off_ceiling",
        unit: None,
        safer_direction: SaferDirection::None,
        widens_remote_reach: false,
        always_an_authority_change: false,
        scopes: &[Scope::Node, Scope::Part],
        personal: false,
        group: Group::SupervisionAndResources,
        changed: Changed::Operated,
        takes_effect: TakesEffect::AtOnce,
        owning_note: SUPERVISION,
    }

    /// How long the heartbeat of a service may be silent before the service counts as stalled.
    ///
    /// A service that only waits for a busy store and then for work is silent for 9.3 s at the most, so the lowest value is
    /// above that.
    SERVICE_STALL_LIMIT: Duration(Figure {
        default: seconds(30),
        lowest: seconds(10),
        highest: seconds(600),
        fixed_floor: None,
        narrower: &[Narrower {
            part: "event_recorder",
            lowest: seconds(18),
            highest: seconds(600),
            reason: "A disk may hold the recorder up for as long as its stop may take, and that is no stall.",
        }],
    }) {
        key: "supervision.service.stall_limit",
        unit: None,
        safer_direction: SaferDirection::None,
        widens_remote_reach: false,
        always_an_authority_change: false,
        scopes: &[Scope::Node, Scope::Part],
        personal: false,
        group: Group::SupervisionAndResources,
        changed: Changed::Operated,
        takes_effect: TakesEffect::AtOnce,
        owning_note: SUPERVISION,
    }

    // The control runtime (AIO-7).

    /// How long an instance of a rule or a sequence may wait for its inputs before it is reported as unable to start. It
    /// counts from the first instant of the instance: nothing looks for the inputs before that.
    RUNTIME_WARMING_LIMIT: Duration(Figure {
        default: minutes(5),
        lowest: minutes(1),
        highest: minutes(60),
        fixed_floor: None,
        narrower: &[],
    }) {
        key: "runtime.warming_limit",
        unit: None,
        safer_direction: SaferDirection::Lower,
        widens_remote_reach: false,
        always_an_authority_change: false,
        scopes: &[Scope::Deployment],
        personal: false,
        group: Group::RuntimeAndSequences,
        changed: Changed::Configured,
        takes_effect: TakesEffect::AtTheNextStartOfTheInstance,
        owning_note: RUNTIME,
    }

    // The site.

    /// The time zone of the site, by its name in the IANA database. It moves every schedule, so each change of it is an
    /// authority change.
    ///
    /// It is the one setting that a node can have another value of today: the node file names a zone, or the head revision
    /// has one. Nothing else gives a zone yet, and both are read when the node starts. A zone that the node does not know
    /// refuses the start, and nothing takes its place.
    SITE_TIME_ZONE: Text(Wording {
        default: "Etc/UTC",
        longest: LONGEST_ZONE_NAME,
        characters: Characters::OfAZoneName,
    }) {
        key: "site.time_zone",
        unit: None,
        safer_direction: SaferDirection::None,
        widens_remote_reach: false,
        always_an_authority_change: true,
        scopes: &[Scope::Site],
        personal: false,
        group: Group::DisplayAndLocale,
        changed: Changed::Configured,
        takes_effect: TakesEffect::AtOnce,
        owning_note: UNITS_LOCALE_TIME,
    }
}
