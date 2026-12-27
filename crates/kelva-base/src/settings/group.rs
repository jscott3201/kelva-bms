//! The settings groups, each of which has one right to change it.

/// Builds the groups from one table, so that none is without a name or without an answer to whether it is a safety group.
macro_rules! groups {
    ($($group:ident $name:literal, is a safety group: $is_one:literal;)+) => {
        /// A settings group. The list is closed, and is the table "Settings groups and who changes them" of the note.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Group {
            $(#[doc = concat!($name, ".")] $group,)+
        }

        impl Group {
            /// Every group, in the order of the note.
            pub const ALL: &[Self] = &[$(Self::$group),+];

            /// What it is called, for a person.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$group => $name,)+
                }
            }

            /// Whether every change of a setting in it is an authority change, whichever way it goes.
            #[must_use]
            pub const fn is_a_safety_group(self) -> bool {
                match self {
                    $(Self::$group => $is_one,)+
                }
            }
        }
    };
}

groups! {
    DisplayAndLocale "Display and locale", is a safety group: false;
    Collection "Collection", is a safety group: false;
    RuntimeAndSequences "Runtime and sequences", is a safety group: false;
    AlarmPhilosophy "Alarm philosophy", is a safety group: false;
    AlarmOperations "Alarm operations", is a safety group: false;
    Notifications "Notifications", is a safety group: false;
    Faults "Faults", is a safety group: false;
    History "History", is a safety group: false;
    Energy "Energy", is a safety group: false;
    Commissioning "Commissioning", is a safety group: false;
    Diagnostics "Diagnostics", is a safety group: false;
    CommandAndSafety "Command and safety", is a safety group: true;
    DeviceActions "Device actions", is a safety group: true;
    AccessAndSessions "Access and sessions", is a safety group: true;
    RemoteAccess "Remote access", is a safety group: true;
    SupervisionAndResources "Supervision and resources", is a safety group: true;
    CertificatesAndCryptography "Certificates and cryptography", is a safety group: true;
    Platform "Platform", is a safety group: true;
    AiAndAgents "AI and agents", is a safety group: true;
    Integration "Integration", is a safety group: false;
}
