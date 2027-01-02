//! What a BACnet network needs to know before it starts.

use std::error::Error;
use std::fmt;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::num::NonZeroUsize;
use std::time::Duration;

use bacnet_ops::DeviceAddress;
use bacnet_types::enums::ObjectType;
use bacnet_types::primitives::ObjectIdentifier;
use kelva_base::id::{DeviceId, NetworkId};

use super::connection::{CLOSING, OPENING};
use crate::contract::StationAddress;

/// The largest instance a device can have. The one above it stands for any device.
pub(super) const LAST_INSTANCE: u32 = ObjectIdentifier::MAX_ADDRESSABLE_INSTANCE;

/// The node's own BACnet/IP port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpPort {
    /// The address of the interface to use, or 0.0.0.0 for any.
    pub interface: Ipv4Addr,
    /// The UDP port, 47808 at most sites. 0 takes a free one.
    pub port: u16,
    /// Where a broadcast goes: the directed broadcast address of the network.
    pub broadcast: Ipv4Addr,
}

/// One network and the device on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkSettings {
    /// The node's id of the network.
    pub network: NetworkId,
    /// The device to read.
    pub device: DeviceSettings,
    /// What the driver may ask for and keep.
    pub limits: Limits,
}

/// One device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceSettings {
    /// The node's id of the device.
    pub id: DeviceId,
    /// The instance the device has, 0 to 4,194,302. Every read checks it: a device that has another
    /// one at this address is not the one that was configured.
    pub instance: u32,
    /// Where it is on the driver's own network. A device behind a router is not read yet.
    pub address: StationAddress,
}

/// What the driver may ask for and keep. Every one has a default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// How often each point is read, from 1 second to a day. 5 seconds by default.
    pub poll_interval: Duration,
    /// How many requests in a row a device may miss before it is offline, at least 1. 3 by default. The
    /// last of them is for a single point, or else one more request for one follows, because the device
    /// may be there and not answer for the points of the others. A point that the device never answers
    /// for is down alone after as many.
    pub misses_before_offline: u32,
    /// How long to wait for an answer, from 100 milliseconds to a minute, in whole milliseconds. 3
    /// seconds by default. It is also the longest wait between two parts of an answer. A request is
    /// sent once; the next regular read is the second try.
    pub request_timeout: Duration,
    /// How long one read of some points may take in all, with every request it needs, every part of
    /// the answers and every wait for the request rate: from the request timeout to 10 minutes. 15
    /// seconds by default. A device that needs longer counts as one that did not answer. It is also how
    /// long a scan may take beside [`scan_wait`](Self::scan_wait), to send its question.
    pub longest_call: Duration,
    /// How many requests the network may carry in one second, from 1 to 1,000. 10 by default.
    /// Whoever looks for a fault gets a quarter of it, and at least one.
    pub requests_per_second: u32,
    /// How long a device that is lost is left alone, at most, before it is asked again: from the
    /// poll interval to a day. A minute by default. The wait begins at the poll interval and
    /// doubles. A point that is down alone is asked for in the same way. While a device is silent,
    /// the link is also closed and opened again, at most once in this time.
    pub longest_probe_wait: Duration,
    /// How many records the exchange log keeps, from 1 to 1,000,000. There is one for each request and one for
    /// each call. 20,000 by default.
    pub exchanges_kept: usize,
    /// How many records of requests can wait to be written into the exchange log, from 1 to 65,536. 1,024 by
    /// default. They wait for a second at the most while the driver runs. One that finds no room is dropped and
    /// counted in [`NetworkHealth::unrecorded`](crate::contract::NetworkHealth::unrecorded).
    pub exchanges_waiting: usize,
    /// How many octets of device text the log keeps in all its records together, at most 16 MiB.
    /// 256 KiB by default. 0 keeps none.
    pub text_octets_kept: usize,
    /// How many bytes of a text the driver hands on, from 1 to 65,536. 1,024 by default. A longer
    /// text is cut and says so.
    pub longest_text: usize,
    /// How many objects of a device an inventory reads, from 1 to 100,000. 4,096 by default. The
    /// others are named as unread.
    pub inventory_objects: usize,
    /// How long an inventory may take, from the request timeout to a day. 10 minutes by default. One
    /// that takes longer ends with what was read before.
    pub inventory_time: Duration,
    /// How long a scan waits for answers, from 100 milliseconds to a minute. 3 seconds by default.
    pub scan_wait: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_secs(5),
            misses_before_offline: 3,
            request_timeout: Duration::from_secs(3),
            longest_call: Duration::from_secs(15),
            requests_per_second: 10,
            longest_probe_wait: MINUTE,
            exchanges_kept: 20_000,
            exchanges_waiting: 1_024,
            text_octets_kept: 256 << 10,
            longest_text: 1_024,
            inventory_objects: 4_096,
            inventory_time: TEN_MINUTES,
            scan_wait: Duration::from_secs(3),
        }
    }
}

const MINUTE: Duration = Duration::from_secs(60);
const TEN_MINUTES: Duration = Duration::from_secs(10 * 60);
pub(super) const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const TENTH: Duration = Duration::from_millis(100);

/// Settings that were checked, in the forms the driver works with.
#[derive(Debug)]
pub(super) struct Checked {
    pub(super) network: NetworkId,
    pub(super) device: DeviceId,
    /// The device's own Device object. Its instance is the one configured.
    pub(super) identity: ObjectIdentifier,
    /// Where the device is, as the stack takes it.
    pub(super) address: DeviceAddress,
    /// The same as it was configured.
    pub(super) station: StationAddress,
    pub(super) exchanges_kept: NonZeroUsize,
    pub(super) exchanges_waiting: NonZeroUsize,
    pub(super) limits: Limits,
}

impl NetworkSettings {
    pub(super) fn check(self) -> Result<Checked, InvalidSettings> {
        let limits = self.limits;
        let (exchanges_kept, exchanges_waiting) = limits.check()?;
        let DeviceSettings {
            id,
            instance,
            address,
        } = self.device;
        let identity = (instance <= LAST_INSTANCE)
            .then(|| ObjectIdentifier::new(ObjectType::DEVICE, instance).ok())
            .flatten()
            .ok_or(InvalidSettings::DeviceInstance(instance))?;
        Ok(Checked {
            network: self.network,
            device: id,
            identity,
            address: station(&address)?,
            station: address,
            exchanges_kept,
            exchanges_waiting,
            limits,
        })
    }
}

impl Limits {
    /// Checks every limit, and gives back the two of the exchange log that a type can hold: how many records it keeps, and
    /// how many can wait for it.
    fn check(&self) -> Result<(NonZeroUsize, NonZeroUsize), InvalidSettings> {
        let ok = [
            (
                (Duration::from_secs(1)..=DAY).contains(&self.poll_interval),
                "poll_interval",
            ),
            (self.misses_before_offline >= 1, "misses_before_offline"),
            (
                (TENTH..=MINUTE).contains(&self.request_timeout)
                    && is_whole_milliseconds(self.request_timeout),
                "request_timeout",
            ),
            (
                (self.request_timeout..=TEN_MINUTES).contains(&self.longest_call),
                "longest_call",
            ),
            (
                (1..=1_000).contains(&self.requests_per_second),
                "requests_per_second",
            ),
            (
                (self.poll_interval..=DAY).contains(&self.longest_probe_wait),
                "longest_probe_wait",
            ),
            (self.exchanges_kept <= 1_000_000, "exchanges_kept"),
            (self.exchanges_waiting <= 64 << 10, "exchanges_waiting"),
            (self.text_octets_kept <= 16 << 20, "text_octets_kept"),
            ((1..=64 << 10).contains(&self.longest_text), "longest_text"),
            (
                (1..=100_000).contains(&self.inventory_objects),
                "inventory_objects",
            ),
            (
                (self.request_timeout..=DAY).contains(&self.inventory_time),
                "inventory_time",
            ),
            ((TENTH..=MINUTE).contains(&self.scan_wait), "scan_wait"),
        ];
        if let Some((_, name)) = ok.into_iter().find(|(ok, _)| !ok) {
            return Err(InvalidSettings::Limit(name));
        }
        let held = |number, name| NonZeroUsize::new(number).ok_or(InvalidSettings::Limit(name));
        Ok((
            held(self.exchanges_kept, "exchanges_kept")?,
            held(self.exchanges_waiting, "exchanges_waiting")?,
        ))
    }

    /// How long an order may wait for its turn at the device.
    ///
    /// Before it are the reads that are under way, side by side, and each of them ends after the
    /// [longest call](Self::longest_call). Or the network is before it, while it closes its link and opens a new one.
    pub(super) fn longest_turn(&self) -> Duration {
        self.longest_call.max(OPENING) + CLOSING
    }
}

/// The stack takes no other timeout: what a device is told must be what is done.
const fn is_whole_milliseconds(time: Duration) -> bool {
    time.subsec_nanos().is_multiple_of(1_000_000)
}

/// The station at `address`, unless it names none or more than one.
fn station(address: &StationAddress) -> Result<DeviceAddress, InvalidSettings> {
    let invalid = || InvalidSettings::Address(address.clone());
    let mac = match address {
        StationAddress::Ip(at) => {
            let ip = at.ip();
            if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() || at.port() == 0 {
                return Err(invalid());
            }
            [&ip.octets()[..], &at.port().to_be_bytes()].concat()
        }
        StationAddress::Mac(mac) => mac.clone(),
    };
    DeviceAddress::local(&mac).map_err(|_| invalid())
}

/// The address of a station in the contract's form.
pub(super) fn station_address(mac: &[u8], is_ip: bool) -> StationAddress {
    match *mac {
        [a, b, c, d, high, low] if is_ip => StationAddress::Ip(SocketAddrV4::new(
            Ipv4Addr::new(a, b, c, d),
            u16::from_be_bytes([high, low]),
        )),
        _ => StationAddress::Mac(mac.to_vec()),
    }
}

/// Why a network was not started. Nothing was opened or sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvalidSettings {
    /// No device can have this instance.
    DeviceInstance(u32),
    /// The address names no station, or more than one.
    Address(StationAddress),
    /// The limit of this name is out of its range, which [`Limits`] gives.
    Limit(&'static str),
}

impl fmt::Display for InvalidSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceInstance(instance) => {
                write!(f, "no BACnet device can have the instance {instance}")
            }
            Self::Address(address) => write!(f, "{address:?} is not the address of one station"),
            Self::Limit(name) => write!(f, "the limit {name} is out of its range"),
        }
    }
}

impl Error for InvalidSettings {}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::time::UNIX_EPOCH;

    use super::*;

    fn settings() -> NetworkSettings {
        NetworkSettings {
            network: NetworkId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
            device: DeviceSettings {
                id: DeviceId::mint(UNIX_EPOCH, [2; 10]).unwrap(),
                instance: 1001,
                address: StationAddress::Ip("192.0.2.7:47808".parse().unwrap()),
            },
            limits: Limits::default(),
        }
    }

    #[test]
    fn the_default_limits_are_valid() {
        let checked = settings().check().unwrap();
        assert_eq!(checked.address.mac(), [192, 0, 2, 7, 0xBA, 0xC0]);
        assert_eq!(checked.station, settings().device.address);
        assert_eq!(checked.identity.instance_number(), 1001);
    }

    /// The guide says these figures: a call may take 15 seconds, and one that hangs shows ten seconds later.
    #[test]
    fn a_call_has_fifteen_seconds_and_the_wait_for_a_turn_a_second_more() {
        let default = Limits::default();
        assert_eq!(default.longest_call, Duration::from_secs(15));
        assert_eq!(default.longest_turn(), Duration::from_secs(16));
        // The network may open its link before an order, also where the calls are short.
        let short = Limits {
            longest_call: Duration::from_secs(3),
            ..default
        };
        assert_eq!(short.longest_turn(), Duration::from_secs(11));
    }

    #[test]
    fn an_instance_no_device_can_have_is_refused() {
        for (instance, valid) in [
            (0, true),
            (4_194_302, true),
            (4_194_303, false),
            (u32::MAX, false),
        ] {
            let mut settings = settings();
            settings.device.instance = instance;
            assert_eq!(settings.check().is_ok(), valid, "{instance}");
        }
    }

    #[test]
    fn an_address_that_is_not_one_station_is_refused() {
        let ip = |text: &str| StationAddress::Ip(text.parse().unwrap());
        for address in [
            ip("255.255.255.255:47808"),
            ip("0.0.0.0:47808"),
            ip("224.0.0.1:47808"),
            ip("192.0.2.7:0"),
            StationAddress::Mac(vec![]),
            StationAddress::Mac(vec![0xFF]),
            StationAddress::Mac(vec![0xFF; 6]),
            StationAddress::Mac(vec![1; 64]),
        ] {
            let mut settings = settings();
            settings.device.address = address.clone();
            assert_eq!(
                settings.check().unwrap_err(),
                InvalidSettings::Address(address)
            );
        }
    }

    /// The user guide names how many records there are.
    #[test]
    fn the_exchange_log_keeps_20_000_records_and_has_room_for_1_024_that_wait() {
        let limits = Limits::default();
        let found = (limits.exchanges_kept, limits.exchanges_waiting);
        assert_eq!(found, (20_000, 1_024));
    }

    #[test]
    fn a_limit_out_of_its_range_is_refused_by_name() {
        type Change = fn(&mut Limits);
        let changes: [(&str, &[Change]); 13] = [
            (
                "poll_interval",
                &[
                    |limits| limits.poll_interval = Duration::from_millis(999),
                    |limits| limits.poll_interval = Duration::MAX,
                ],
            ),
            (
                "misses_before_offline",
                &[|limits| {
                    limits.misses_before_offline = 0;
                }],
            ),
            (
                "request_timeout",
                &[
                    |limits| limits.request_timeout = Duration::ZERO,
                    |limits| limits.request_timeout = Duration::MAX,
                    |limits| limits.request_timeout = Duration::from_micros(200_500),
                ],
            ),
            (
                "longest_call",
                &[
                    |limits| limits.longest_call = Duration::from_millis(2_999),
                    |limits| limits.longest_call = Duration::MAX,
                ],
            ),
            (
                "requests_per_second",
                &[
                    |limits| limits.requests_per_second = 0,
                    |limits| limits.requests_per_second = 1_001,
                ],
            ),
            (
                "longest_probe_wait",
                &[
                    |limits| limits.longest_probe_wait = Duration::from_secs(4),
                    |limits| limits.longest_probe_wait = Duration::MAX,
                ],
            ),
            (
                "exchanges_kept",
                &[
                    |limits| limits.exchanges_kept = 0,
                    |limits| limits.exchanges_kept = usize::MAX,
                ],
            ),
            (
                "exchanges_waiting",
                &[
                    |limits| limits.exchanges_waiting = 0,
                    |limits| limits.exchanges_waiting = usize::MAX,
                ],
            ),
            (
                "text_octets_kept",
                &[|limits| {
                    limits.text_octets_kept = usize::MAX;
                }],
            ),
            (
                "longest_text",
                &[
                    |limits| limits.longest_text = 0,
                    |limits| limits.longest_text = usize::MAX,
                ],
            ),
            (
                "inventory_objects",
                &[
                    |limits| limits.inventory_objects = 0,
                    |limits| limits.inventory_objects = usize::MAX,
                ],
            ),
            (
                "inventory_time",
                &[
                    |limits| limits.inventory_time = Duration::from_millis(2_999),
                    |limits| limits.inventory_time = Duration::MAX,
                ],
            ),
            (
                "scan_wait",
                &[
                    |limits| limits.scan_wait = Duration::ZERO,
                    |limits| limits.scan_wait = Duration::MAX,
                ],
            ),
        ];
        for (name, changes) in changes {
            for change in changes {
                let mut settings = settings();
                change(&mut settings.limits);
                assert_eq!(settings.check().unwrap_err(), InvalidSettings::Limit(name));
            }
        }
    }
}
