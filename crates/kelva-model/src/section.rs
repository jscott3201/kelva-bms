//! The sections of the site configuration.

/// One of the parts that make up a site revision. Every piece of site configuration is in exactly one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    /// What the building is: buildings, spaces, equipment, groups, what the points mean and how all of it
    /// belongs together.
    Model,
    /// Networks, devices, points and their addresses, and how they are read.
    Drivers,
    /// What may be commanded and within what: the allow list, limits, the level table and qualification.
    Command,
    /// Programs, bindings and deployments, each with its mode: shadow, active or retired.
    ///
    /// That a deployment is holding, parked, suspended or needs rebinding is what it does and not what somebody
    /// has configured. It is never published.
    Control,
    /// What is configured of the site's services: alarm classes and the gate of a fault rule.
    ///
    /// What an operator changes in daily work belongs to the services too, and is in no revision: alarm rules
    /// and routes, recording policy, the content of schedules and calendars, snoozes and exclusions.
    Services,
    /// People, agents, applications, roles, grants and how they sign in.
    Access,
    /// The settings of the site and of parts of it. The site's time zone is here and nowhere else.
    Settings,
}

impl Section {
    /// Every section.
    pub const ALL: [Self; 7] = [
        Self::Model,
        Self::Drivers,
        Self::Command,
        Self::Control,
        Self::Services,
        Self::Access,
        Self::Settings,
    ];

    /// Its one spelling. It is part of what the digest of a revision is made from, and it is written here only.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Drivers => "drivers",
            Self::Command => "command",
            Self::Control => "control",
            Self::Services => "services",
            Self::Access => "access",
            Self::Settings => "settings",
        }
    }
}
