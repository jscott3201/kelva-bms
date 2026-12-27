//! The sections of the site configuration.

/// Makes [`Section`] of one list, so that no section can be left out of [`Section::ALL`] or have no name.
macro_rules! sections {
    ($($(#[$doc:meta])* $section:ident = $name:literal,)*) => {
        /// One of the parts that make up a site revision. Every piece of site configuration is in exactly one.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Section {
            $($(#[$doc])* $section,)*
        }

        impl Section {
            /// Every section, each at the place that it has as a number.
            pub const ALL: [Self; [$($name),*].len()] = [$(Self::$section),*];

            /// Its one spelling. It is part of what the digest of a revision is made from.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$section => $name,)*
                }
            }
        }
    };
}

sections! {
    /// What the building is: buildings, spaces, equipment, groups, what the points mean and how all of it
    /// belongs together.
    Model = "model",
    /// Networks, devices, points and their addresses, and how they are read.
    Drivers = "drivers",
    /// What may be commanded and within what: the allow list, limits, the level table and qualification.
    Command = "command",
    /// Programs, bindings and deployments, each with its mode: shadow, active or retired.
    ///
    /// That a deployment is holding, parked, suspended or needs rebinding is what it does and not what somebody
    /// has configured. It is never published.
    Control = "control",
    /// What is configured of the site's services: alarm classes and the gate of a fault rule.
    ///
    /// What an operator changes in daily work belongs to the services too, and is in no revision: alarm rules
    /// and routes, recording policy, the content of schedules and calendars, snoozes and exclusions.
    Services = "services",
    /// People, agents, applications, roles, grants and how they sign in.
    Access = "access",
    /// The settings of the site and of parts of it. The site's time zone is here and nowhere else.
    Settings = "settings",
}
