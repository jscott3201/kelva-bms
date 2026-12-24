//! What can happen to the building and its node, and how such a thing is made up.

use std::time::Duration;

use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::Point as Simulated;
use kelva_points::command::WriteRequest;
use proptest::prelude::*;

use crate::support::{FAN, Halt, SETPOINT, set, turn};
use crate::wire::{Fate, IN_FLIGHT};

/// The degrees that the node is asked for.
const DEGREES: [u8; 3] = [18, 21, 24];

/// What somebody wants, or writes to the node's slot without it.
#[derive(Clone, Copy, Debug)]
pub enum Ask {
    Degrees(u8),
    Fan(bool),
}

impl Ask {
    pub fn request(self, number: usize) -> WriteRequest {
        let key = format!("key-{number}");
        match self {
            Self::Degrees(degrees) => set(&key, degrees.into()),
            Self::Fan(on) => turn(&key, on),
        }
    }

    pub const fn point(self) -> Simulated {
        match self {
            Self::Degrees(_) => SETPOINT,
            Self::Fan(_) => FAN,
        }
    }

    pub fn value(self) -> PropertyValue {
        match self {
            Self::Degrees(degrees) => PropertyValue::Real(degrees.into()),
            Self::Fan(on) => PropertyValue::Enumerated(on.into()),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Asks for this for so many seconds, and does not wait for the answer.
    Write { ask: Ask, lasts: u16 },
    /// Asks for what was asked for last once more, with another end. It may be released as soon as the node
    /// has a claim for it.
    Renew { lasts: u16, is_released: bool },
    /// Asks for the same as the request with this number again, with the same key.
    Again(u8),
    /// Releases one of the claims that were made.
    Release(u8),
    /// Releases every claim that is open, so many times, and the one that was made last.
    ReleaseAll(u8),
    /// Lets time pass.
    Pass(Duration),
    /// What becomes of the requests that write a value from now on, and of those that release.
    Writes(Fate, Fate),
    /// The device makes a number out of each step of five degrees from now on, or takes them as they are.
    Rounds(bool),
    /// What the device does with requests from now on.
    Device(Answers),
    /// Somebody else writes this to the node's slot.
    Foreign(Ask),
    /// Somebody else empties the node's slot.
    Emptied(Simulated),
    /// Somebody else uses a stronger slot, or no longer.
    Stronger(bool),
    /// Another device is at the address, or the right one again. It may have forgotten its slots.
    Exchange { is_right: bool, forgets: bool },
    /// The file of the node is taken away, or put back.
    Disk(bool),
    /// So many seconds of the boot clock are confirmed as lost.
    TimeLost(u16),
    /// The part that asks for everything but releases ends or is given up, and is started again.
    PartEnds,
    /// The node stops at this point, loses its power, and starts again after some seconds.
    Crash {
        halt: Option<Halt>,
        restart: Restart,
        seconds: u16,
    },
    /// The wait for the clock is over, if there is one, and the clock is trusted or not.
    WaitEnds { is_trusted: bool },
    /// If the node waits for the clock, nobody says that this is over, for longer than it may wait.
    WaitHangs,
}

#[derive(Clone, Copy, Debug)]
pub enum Restart {
    /// The process alone. The boot clock goes on, and so does a wait for the clock.
    Process,
    /// The machine, whose clock is trusted at once or never.
    Machine { is_trusted: bool },
    /// The machine, and the node waits for its clock.
    MachineWaits,
}

#[derive(Clone, Copy, Debug)]
pub enum Answers {
    Promptly,
    /// After 400 milliseconds, so that other things happen while a request is under way.
    Slowly,
    /// It carries requests out, and its answers get lost.
    Never,
    /// It takes no requests.
    Silent,
}

fn any_fate() -> impl Strategy<Value = Fate> {
    // At any moment for as long as the driver says that a request may be on its way.
    let after = || (0..60_u32).prop_map(|tenths| IN_FLIGHT * tenths / 60);
    prop_oneof![
        3 => Just(Fate::Arrives),
        2 => Just(Fate::Lost),
        2 => after().prop_map(Fate::Late),
        1 => after().prop_map(Fate::ShownLate),
        1 => Just(Fate::ReadBackLost),
    ]
}

pub fn any_event() -> impl Strategy<Value = Event> {
    let degrees = |degrees| proptest::sample::select(degrees).prop_map(Ask::Degrees);
    let ask = prop_oneof![
        3 => degrees(DEGREES.to_vec()),
        1 => any::<bool>().prop_map(Ask::Fan),
    ];
    // Now and then a value of the node.
    let foreign = degrees(vec![26, 27, 26, 27, 26, 27, 21]);
    let emptied = proptest::sample::select(vec![SETPOINT, SETPOINT, FAN]);
    let device = proptest::sample::select(vec![
        Answers::Promptly,
        Answers::Promptly,
        Answers::Slowly,
        Answers::Never,
        Answers::Silent,
    ]);
    let halt = proptest::option::of(proptest::sample::select(vec![
        Halt::BeforeWrite,
        Halt::AfterWrite,
        Halt::BeforeRelease,
        Halt::AfterRelease,
    ]));
    let restart = prop_oneof![
        3 => Just(Restart::Process),
        2 => any::<bool>().prop_map(|is_trusted| Restart::Machine { is_trusted }),
        3 => Just(Restart::MachineWaits),
    ];
    let time = prop_oneof![
        (0..80_u64).prop_map(|tenths| Duration::from_millis(100 * tenths)),
        (3..90_u64).prop_map(Duration::from_secs),
    ];
    prop_oneof![
        6 => (ask, 5..120_u16).prop_map(|(ask, lasts)| Event::Write { ask, lasts }),
        2 => (5..120_u16, any::<bool>())
            .prop_map(|(lasts, is_released)| Event::Renew { lasts, is_released }),
        1 => any::<u8>().prop_map(Event::Again),
        3 => any::<u8>().prop_map(Event::Release),
        2 => (1..4_u8).prop_map(Event::ReleaseAll),
        6 => time.prop_map(Event::Pass),
        4 => (any_fate(), any_fate())
            .prop_map(|(values, releases)| Event::Writes(values, releases)),
        1 => any::<bool>().prop_map(Event::Rounds),
        3 => device.prop_map(Event::Device),
        2 => foreign.prop_map(Event::Foreign),
        1 => emptied.prop_map(Event::Emptied),
        1 => any::<bool>().prop_map(Event::Stronger),
        2 => (any::<bool>(), any::<bool>())
            .prop_map(|(is_right, forgets)| Event::Exchange { is_right, forgets }),
        1 => any::<bool>().prop_map(Event::Disk),
        1 => (0..60_u16).prop_map(Event::TimeLost),
        1 => Just(Event::PartEnds),
        3 => (halt, restart, 0..60_u16).prop_map(|(halt, restart, seconds)| {
            Event::Crash { halt, restart, seconds }
        }),
        2 => any::<bool>().prop_map(|is_trusted| Event::WaitEnds { is_trusted }),
        1 => Just(Event::WaitHangs),
    ]
}
