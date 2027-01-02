//! The states that are told of a network and of a device, each with its one word, and how a device counts.

use std::fmt;

use kelva_base::id::{DeviceId, EntityId, NetworkId};
use kelva_base::told_state::Ranked;
use kelva_drivers::contract::{DeviceState, NetworkState};
use serde::Serialize;

use super::entries::{DeviceEvidence, Evidence, NetworkEvidence};

/// The states of a network or those of a device, from the best to the worst.
pub(in crate::node) trait State: Ranked + Serialize + fmt::Debug + 'static {
    /// The id of what is in such a state.
    type Of: Copy + Ord + fmt::Display + Into<EntityId> + 'static;
    /// What an entry says beside the state.
    type Evidence: Evidence<Self>;

    /// Every one of them, in their order. The first is the best.
    const ALL: &'static [Self];

    /// Its one word, in the store and in the journal.
    fn word(self) -> &'static str;
}

/// Makes the states of a network or of a device of one list. The words of it stay for good.
macro_rules! states {
    ($(#[$doc:meta])+ $states:ident of $id:ty, $evidence:ty {
        $(#[$says_best:meta])+ $best:ident = $best_word:literal,
        $($(#[$says:meta])+ $state:ident = $word:literal,)+
    }) => {
        $(#[$doc])+
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
        #[cfg_attr(test, derive(schemars::JsonSchema), schemars(inline))]
        pub(in crate::node) enum $states {
            $(#[$says_best])+
            #[serde(rename = $best_word)]
            $best,
            $($(#[$says])+ #[serde(rename = $word)] $state,)+
        }

        impl Ranked for $states {
            const BEST: Self = Self::$best;
        }

        impl State for $states {
            type Of = $id;
            type Evidence = $evidence;

            const ALL: &'static [Self] = &[Self::$best, $(Self::$state),+];

            fn word(self) -> &'static str {
                match self {
                    Self::$best => $best_word,
                    $(Self::$state => $word,)+
                }
            }
        }
    };
}

states! {
    /// What is told of a network.
    NetworkTold of NetworkId, NetworkEvidence {
        /// Its link is open. A device of it may be lost: the entry of that device says so.
        Up = "up",
        /// Its link is open, and the network itself does not do what it should.
        Degraded = "degraded",
        /// Its task failed, and its link is not open again yet.
        Down = "down",
    }
}

states! {
    /// What is told of a device.
    DeviceTold of DeviceId, DeviceEvidence {
        /// It answers.
        Online = "online",
        /// It answers, and too slowly.
        Slow = "slow",
        /// It answers again, and nobody has confirmed yet that it is the one that was configured.
        BackUnconfirmed = "back_unconfirmed",
        /// It is another one than it was: its version, its objects or what it can do.
        Changed = "changed",
        /// It answers at another address.
        Moved = "moved",
        /// It does not answer.
        Offline = "offline",
        /// There is no way to it.
        NoRoute = "no_route",
        /// Another device answers in its place.
        Replaced = "replaced",
    }
}

/// How a device counts that the driver has in the state `device`, on a network in the state `network`. `None` when nobody
/// can know that, and then nothing is told of it: nothing was asked of it yet, or its network has no open link. That is the
/// trouble of the network and not its own, whatever the driver still has of it.
///
/// Whoever builds a state of a device that the driver does not have yet adds its line here.
pub(super) const fn counts_as(network: NetworkState, device: DeviceState) -> Option<DeviceTold> {
    match network {
        NetworkState::Up | NetworkState::Degraded => {}
        NetworkState::Starting | NetworkState::Down { .. } | NetworkState::Stopped => return None,
    }
    match device {
        DeviceState::NotAsked => None,
        DeviceState::Online => Some(DeviceTold::Online),
        DeviceState::Offline => Some(DeviceTold::Offline),
        DeviceState::Replaced => Some(DeviceTold::Replaced),
    }
}
