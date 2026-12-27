//! The prefix register: the one table of entity kinds.

use std::cmp::Ordering;

use super::{Id, Kind, sealed};

/// Builds the kinds, their types and their id aliases from one table, so none can be left out.
macro_rules! register {
    ($($prefix:literal $kind:ident $id:ident $name:literal;)+) => {
        /// A kind of entity: one row of the prefix register.
        ///
        /// The register is closed and this enum is all of it. A new kind of entity adds a row to
        /// the table in this file, and a prefix is never given to another kind.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum EntityKind {
            $(#[doc = concat!("`", $prefix, "_`, ", $name, ".")] $kind,)+
        }

        impl EntityKind {
            /// Every kind, in the register's order.
            pub const ALL: &[Self] = &[$(Self::$kind),+];

            /// The two letters an id of this kind starts with, without the `_`.
            #[must_use]
            pub const fn prefix(self) -> &'static str {
                match self {
                    $(Self::$kind => $prefix,)+
                }
            }

            /// What the kind is called, in lower case, for a message a person reads.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$kind => $name,)+
                }
            }
        }

        /// The kinds as types, for [`Id<K>`](Id). Code mostly uses the aliases, such as
        /// [`PointId`].
        pub mod kind {
            use super::{EntityKind, Kind, sealed};

            $(
                #[doc = concat!("The kind ", $name, ", `", $prefix, "_`.")]
                #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
                pub enum $kind {}

                impl sealed::Sealed for $kind {}

                impl Kind for $kind {
                    const KIND: EntityKind = EntityKind::$kind;
                }
            )+
        }

        $(
            #[doc = concat!("An id of the kind ", $name, ", `", $prefix, "_`.")]
            pub type $id = Id<kind::$kind>;
        )+
    };
}

register! {
    // Site model (AIO-9).
    "st" Site SiteId "site";
    "bd" Building BuildingId "building";
    "sp" Space SpaceId "space";
    "eq" Equipment EquipmentId "equipment";
    "gr" EquipmentGroup EquipmentGroupId "equipment group";
    "pt" Point PointId "point";
    "pf" ProposedFact ProposedFactId "proposed fact";
    // One installed box (AIO-17). A replaced box gets a new node id; the site keeps its own.
    "nd" Node NodeId "node";
    // Driver binding (AIO-8).
    "nw" Network NetworkId "driver network";
    "dv" Device DeviceId "field device";
    // Sequence deployment (AIO-31).
    "pg" Program ProgramId "program record";
    "bn" Binding BindingId "binding";
    "dp" Deployment DeploymentId "deployment";
    // People, access and configuration (AIO-17).
    "us" Person PersonId "person";
    "ag" Agent AgentId "agent";
    "sv" Service ServiceId "node service";
    "ap" Application ApplicationId "outside application";
    "gt" Grant GrantId "grant";
    "tk" Token TokenId "token";
    "se" Secret SecretId "secret";
    "dr" Draft DraftId "draft";
    // One run of numbers of the node journal (AIO-446). A store that goes back to older numbers gets a new one.
    "jn" Journal JournalId "journal";
    // Site services.
    "sc" Schedule ScheduleId "schedule";
    "ca" Calendar CalendarId "calendar";
    "cl" Claim ClaimId "claim";
    "al" Alarm AlarmId "alarm";
    "ar" AlarmRule AlarmRuleId "alarm rule";
    "ac" AlarmClass AlarmClassId "alarm class";
    "fc" FaultCase FaultCaseId "fault case";
    "wi" WorkItem WorkItemId "work item";
    // A validated plan that waits for approval (AIO-18), not a fact proposed for the site model.
    "pr" Proposal ProposalId "proposal";
    "de" DemandEvent DemandEventId "demand event";
}

impl EntityKind {
    /// The kind whose ids start with `prefix`, given without the `_`. `None` when no row has it.
    #[must_use]
    pub fn from_prefix(prefix: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|kind| kind.prefix() == prefix)
    }
}

/// Kinds order by prefix, so that ids of mixed kinds order as their texts do.
impl Ord for EntityKind {
    fn cmp(&self, other: &Self) -> Ordering {
        self.prefix().cmp(other.prefix())
    }
}

impl PartialOrd for EntityKind {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
