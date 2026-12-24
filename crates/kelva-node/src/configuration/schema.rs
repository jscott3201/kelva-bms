//! The first pass: each section by itself.
//!
//! A row here holds what was sound in a section, field by field, with its place. The passes after this one
//! look at the fields that are there, so one mistake hides no other.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::num::NonZeroU32;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::time::Duration;

use kelva_api::COMMANDS_PER_MINUTE;
use kelva_base::digest::Digest;
use kelva_base::id::{DeviceId, EquipmentId, NetworkId, PointId};
use kelva_base::time_zone::{SystemZones, TimeZone, choose_utc};
use kelva_points::command::LevelTable;
use kelva_points::point::{Accepts, Kind, PointUnit, Scale, Unit};
use kelva_points::text::FieldText;
use kelva_runtime::author::Author;
use kelva_runtime::binding::{DeviceFault, OutOfService};

use super::finding::{Place, Problem, name_of};
use super::level_table;
use super::section::{Field, Found, Section, is_one_station};

/// The last instance that a BACnet object, and so a device, can have. The driver has the same limit.
const LAST_INSTANCE: i64 = 4_194_302;

/// The longest stale-after, in seconds: three missed reads at the slowest of the poll classes that the
/// driver binding note proposes, which is 5 minutes.
const LONGEST_STALE_AFTER: i64 = 15 * 60;

/// The most commands in a minute that a file can ask for. The ledger keeps about a kilobyte of each for good, so
/// a program that asks without end makes most of a gigabyte a day with this many.
const MOST_COMMANDS_PER_MINUTE: i64 = 600;

/// All sections of the file. `None` is one that is missing or is no table.
#[derive(Debug)]
pub(super) struct File {
    pub(super) time_zone: Option<TimeZone>,
    pub(super) network: Option<Network>,
    pub(super) device: Option<Device>,
    pub(super) points: Option<Vec<PointRow>>,
    pub(super) rule: Option<Rule>,
    pub(super) level_table: Option<LevelTable>,
    /// The points that may be commanded. An entry that is no id is left out.
    pub(super) allow_list: Option<Vec<Found<PointId>>>,
    pub(super) store: Option<PathBuf>,
    pub(super) api: Option<Api>,
}

#[derive(Debug)]
pub(super) struct Network {
    pub(super) id: Option<Found<NetworkId>>,
    pub(super) interface: Option<Found<Ipv4Addr>>,
    pub(super) port: Option<Found<u16>>,
    pub(super) broadcast: Option<Found<Ipv4Addr>>,
}

#[derive(Debug)]
pub(super) struct Device {
    pub(super) id: Option<Found<DeviceId>>,
    pub(super) instance: Option<Found<u32>>,
    pub(super) address: Option<Found<SocketAddrV4>>,
}

#[derive(Debug, Default)]
pub(super) struct PointRow {
    pub(super) id: Option<Found<PointId>>,
    pub(super) name: Option<Found<FieldText>>,
    pub(super) device: Option<Found<DeviceId>>,
    pub(super) object: Option<Found<ObjectType>>,
    pub(super) instance: Option<Found<u32>>,
    pub(super) accepts: Option<Accepts>,
    pub(super) stale_after: Option<Found<Duration>>,
}

#[derive(Debug)]
pub(super) struct Rule {
    pub(super) library_id: Option<Found<String>>,
    pub(super) program_key: Option<Found<String>>,
    pub(super) equipment: Option<Found<EquipmentId>>,
    pub(super) inputs: Option<Found<Vec<InputRow>>>,
}

#[derive(Debug, Default)]
pub(super) struct InputRow {
    pub(super) input: Option<Found<String>>,
    pub(super) point: Option<Found<PointId>>,
    pub(super) device_fault: Option<DeviceFault>,
    pub(super) out_of_service: Option<OutOfService>,
}

#[derive(Debug)]
pub(super) struct Api {
    pub(super) address: SocketAddr,
    pub(super) commands_per_minute: NonZeroU32,
}

/// A type of BACnet object whose present value can be a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ObjectType {
    /// The number of the type in the protocol.
    pub(super) number: u16,
    /// The kind of value that the driver makes of its present value.
    pub(super) kind: Kind,
    /// Whether an object of this type can have a priority array.
    pub(super) takes_commands: bool,
}

const fn object(number: u16, kind: Kind, takes_commands: bool) -> ObjectType {
    ObjectType {
        number,
        kind,
        takes_commands,
    }
}

/// The types under the names that the protocol gives them.
pub(super) const OBJECT_TYPES: &[(&str, ObjectType)] = &[
    ("analog-input", object(0, Kind::Number, false)),
    ("analog-output", object(1, Kind::Number, true)),
    ("analog-value", object(2, Kind::Number, true)),
    ("binary-input", object(3, Kind::Boolean, false)),
    ("binary-output", object(4, Kind::Boolean, true)),
    ("binary-value", object(5, Kind::Boolean, true)),
    ("multi-state-input", object(13, Kind::Multistate, false)),
    ("multi-state-output", object(14, Kind::Multistate, true)),
    ("multi-state-value", object(19, Kind::Multistate, true)),
    ("characterstring-value", object(40, Kind::Text, true)),
];

/// Reads the whole file, whose bytes have this digest. `zones` is the zone data of the operating system.
pub(super) fn read(file: &Section<'_>, digest: Digest, zones: &SystemZones) -> File {
    let time_zone = match file.optional("site") {
        Some(field) => field.table(|section| time_zone(section, zones)).flatten(),
        None => Some(utc(file, "site.time_zone", zones)),
    };
    let network = file.required("network");
    let device = file.required("device");
    let points = file.required("points");
    let rule = file.required("rule");
    let level_table = file.required("level_table");
    let allow_list = file.required("allow_list");
    let store = file.required("store");
    let api = file.required("api");
    File {
        time_zone,
        network: network.and_then(|field| field.table(self::network)),
        device: device.and_then(|field| field.table(self::device)),
        points: points.and_then(|field| self::points(&field)),
        rule: rule.and_then(|field| field.table(|section| self::rule(section, digest))),
        level_table: level_table.and_then(|field| field.table(level_table::read)?),
        allow_list: allow_list.and_then(|field| field.table(self::allow_list)?),
        store: store.and_then(|field| field.table(self::store)?),
        api: api.and_then(|field| field.table(self::api)?),
    }
}

fn time_zone(section: &Section<'_>, zones: &SystemZones) -> Option<TimeZone> {
    const KEY: &str = "time_zone";
    match section.optional(KEY) {
        Some(field) => Some(field.time_zone(zones)?.value),
        None => Some(utc(section, KEY, zones)),
    }
}

/// The time zone of a site that names none, by `key` in this table. That of the operating system is not asked: whoever
/// set up the machine may have had another place in mind, or none.
fn utc(section: &Section<'_>, key: &'static str, zones: &SystemZones) -> TimeZone {
    let utc = choose_utc(zones);
    section.apply_default(key, format!("{:?}", utc.name().as_str()));
    utc
}

fn network(section: &Section<'_>) -> Network {
    const STATION: &str = "the IPv4 address of one interface of this machine, such as 192.0.2.10";
    const BROADCAST: &str = "the IPv4 broadcast address of the network, such as 192.0.2.255";
    let is_broadcast = |address: &Ipv4Addr| is_one_station(*address) || address.is_broadcast();
    Network {
        id: section.required("id").and_then(|field| field.id()),
        interface: section
            .required("interface")
            .and_then(|field| field.parsed(STATION, |address| is_one_station(*address))),
        // Port 0 is a free one, another at every start.
        port: section
            .required("port")
            .and_then(|field| whole(&field, 1..=u16::MAX.into())),
        broadcast: section
            .required("broadcast")
            .and_then(|field| field.parsed(BROADCAST, is_broadcast)),
    }
}

fn device(section: &Section<'_>) -> Device {
    const ADDRESS: &str =
        "the IPv4 address and the UDP port of one device, such as 192.0.2.20:47808";
    let is_device = |address: &SocketAddrV4| is_one_station(*address.ip()) && address.port() != 0;
    Device {
        id: section.required("id").and_then(|field| field.id()),
        instance: section
            .required("instance")
            .and_then(|field| whole(&field, 0..=LAST_INSTANCE)),
        address: section
            .required("address")
            .and_then(|field| field.parsed(ADDRESS, is_device)),
    }
}

fn points(field: &Field<'_>) -> Option<Vec<PointRow>> {
    let list = field.list()?;
    // An entry that is no table has no id, and counts as a point all the same.
    let rows = list.iter().map(|entry| entry.table(point));
    Some(rows.map(Option::unwrap_or_default).collect())
}

fn point(section: &Section<'_>) -> PointRow {
    const KINDS: &[(&str, Kind)] = &[
        (name_of(Kind::Number), Kind::Number),
        (name_of(Kind::Boolean), Kind::Boolean),
        (name_of(Kind::Multistate), Kind::Multistate),
        (name_of(Kind::Text), Kind::Text),
    ];
    let id = section.required("id").and_then(|field| field.id());
    let name = section.required("name").and_then(|field| field.words());
    let device = section.required("device").and_then(|field| field.id());
    let mut object = section
        .required("object_type")
        .and_then(|field| field.one_of(OBJECT_TYPES));
    let instance = section
        .required("object_instance")
        .and_then(|field| whole(&field, 0..=LAST_INSTANCE));
    // The driver reads the unit of a present value and of no other property, so nobody would notice a
    // number in the wrong unit there.
    if let Some(field) = section.required("property") {
        field.one_of(&[("present-value", ())]);
    }
    let kind_field = section.required("kind");
    let mut kind = kind_field.as_ref().and_then(|field| field.one_of(KINDS));
    if let (Some(field), Some(given), Some(of_object)) = (&kind_field, &kind, &object)
        && of_object.value.kind != given.value
    {
        field.refuse(Problem::KindOfObject(of_object.value.kind));
        // One of the two is wrong, and nobody knows which. So nothing is told that follows from either.
        (kind, object) = (None, None);
    }
    let stale_after = section
        .required("stale_after_seconds")
        .and_then(|field| whole(&field, 1..=LONGEST_STALE_AFTER));
    PointRow {
        id,
        name,
        device,
        object,
        instance,
        accepts: accepts(section, kind.map(|found| found.value)),
        stale_after: stale_after.map(|Found { value, place }| Found {
            value: Duration::from_secs(value),
            place,
        }),
    }
}

/// The values that a point of this kind takes: its unit, and the lowest and the highest that can be true.
fn accepts(section: &Section<'_>, kind: Option<Kind>) -> Option<Accepts> {
    match kind {
        Some(Kind::Number) => {
            let unit = unit(section);
            let range = range(section, |field| field.number());
            Some(Accepts::Number {
                unit: unit?,
                range: Some(range?),
            })
        }
        Some(Kind::Multistate) => {
            section.forbid("unit", "`kind = \"multistate\"`");
            section.forbid("scale", "`kind = \"multistate\"`");
            let range = range(section, |field| whole(field, 1..=u32::MAX.into()));
            Some(Accepts::Multistate {
                range: Some(range?),
            })
        }
        Some(Kind::Boolean) => {
            for key in ["unit", "scale", "range"] {
                section.forbid(key, "`kind = \"boolean\"`");
            }
            Some(Accepts::Boolean)
        }
        Some(Kind::Text) => {
            for key in ["unit", "scale", "range"] {
                section.forbid(key, "`kind = \"text\"`");
            }
            Some(Accepts::Text)
        }
        None => {
            // They are keys of a point all the same.
            for key in ["unit", "scale", "range"] {
                section.optional(key);
            }
            None
        }
    }
}

/// `None` is a mistake, and `Some(None)` a number that has no unit, which the file has to say.
fn unit(section: &Section<'_>) -> Option<Option<PointUnit>> {
    const SCALES: &[(&str, Scale)] = &[
        ("absolute", Scale::Absolute),
        ("difference", Scale::Difference),
    ];
    let units: Vec<(&str, Option<Unit>)> = Unit::ALL
        .iter()
        .map(|unit| (unit.code(), Some(*unit)))
        .chain([("none", None)])
        .collect();
    let unit = section
        .required("unit")
        .and_then(|field| field.one_of(&units));
    match unit.map(|found| found.value) {
        Some(Some(unit)) => {
            let scale = section.needed("scale", "a unit")?.one_of(SCALES)?.value;
            Some(Some(PointUnit { unit, scale }))
        }
        Some(None) => {
            section.forbid("scale", "`unit = \"none\"`");
            Some(None)
        }
        None => {
            section.optional("scale");
            None
        }
    }
}

/// Two values, the first below the second.
fn range<T: PartialOrd>(
    section: &Section<'_>,
    read: impl Fn(&Field<'_>) -> Option<Found<T>>,
) -> Option<RangeInclusive<T>> {
    let field = section.required("range")?;
    let ends = field.list()?;
    let [lowest, highest] = ends.as_slice() else {
        field.refuse(Problem::NotARange);
        return None;
    };
    let (lowest, highest) = (read(lowest), read(highest));
    let (lowest, highest) = (lowest?.value, highest?.value);
    if lowest < highest {
        Some(lowest..=highest)
    } else {
        field.refuse(Problem::NotARange);
        None
    }
}

fn rule(section: &Section<'_>, file: Digest) -> Rule {
    let text = |key| {
        let Found { value, place } = section.required(key)?.text()?;
        Some(Found {
            value: value.to_owned(),
            place,
        })
    };
    let inputs = section.required("inputs").and_then(|field| {
        let list = field.list()?;
        let rows = list
            .iter()
            .map(|entry| entry.table(|section| input(section, file)));
        Some(Found {
            value: rows.map(Option::unwrap_or_default).collect(),
            // An input that is not bound is missing from the rule, so its line is that of the rule.
            place: Place {
                line: section.place.line,
                key: field.place.key,
            },
        })
    });
    Rule {
        library_id: text("library_id"),
        program_key: text("program_key"),
        equipment: section.required("equipment").and_then(|field| field.id()),
        inputs,
    }
}

fn input(section: &Section<'_>, file: Digest) -> InputRow {
    let input = section.required("input").and_then(|field| field.text());
    InputRow {
        input: input.map(|Found { value, place }| Found {
            value: value.to_owned(),
            place,
        }),
        point: section.required("point").and_then(|field| field.id()),
        device_fault: device_fault(section, file),
        out_of_service: out_of_service(section),
    }
}

/// What a fault that the device reports does. The runtime host note names the default, hold, and the type
/// of the runtime has it. Whoever may write the file approves the pass that is in it, so the file is who approved it.
fn device_fault(section: &Section<'_>, file: Digest) -> Option<DeviceFault> {
    const KEY: &str = "device_fault";
    const REASON: &str = "device_fault_reason";
    const PASS: &str = "`device_fault = \"pass\"`";
    const HOLD: &str = "`device_fault = \"hold\"`, which is the default";
    let passes = match section.optional(KEY) {
        Some(field) => field.one_of(&[("hold", false), ("pass", true)]),
        None => {
            section.forbid(REASON, HOLD);
            let default = DeviceFault::default();
            let name = match default {
                DeviceFault::Hold => "hold",
                DeviceFault::Pass { .. } => "pass",
            };
            section.apply_default(KEY, format!("{name:?}"));
            return Some(default);
        }
    };
    match passes.map(|found| found.value) {
        Some(true) => {
            let reason = section.needed(REASON, PASS)?.words()?.value;
            Some(DeviceFault::Pass {
                reason,
                approved_by: Author::NodeFile(file),
            })
        }
        Some(false) => {
            section.forbid(REASON, HOLD);
            Some(DeviceFault::Hold)
        }
        None => {
            section.optional(REASON);
            None
        }
    }
}

/// What a point that is out of service does. The runtime host note names the default, pass, and the type of
/// the runtime has it.
fn out_of_service(section: &Section<'_>) -> Option<OutOfService> {
    const KEY: &str = "out_of_service";
    if let Some(field) = section.optional(KEY) {
        let choices = [("pass", OutOfService::Pass), ("hold", OutOfService::Hold)];
        return Some(field.one_of(&choices)?.value);
    }
    let default = OutOfService::default();
    let name = match default {
        OutOfService::Pass => "pass",
        OutOfService::Hold => "hold",
    };
    section.apply_default(KEY, format!("{name:?}"));
    Some(default)
}

fn allow_list(section: &Section<'_>) -> Option<Vec<Found<PointId>>> {
    let entries = section.required("points")?.list()?;
    Some(entries.iter().filter_map(Field::id).collect())
}

fn store(section: &Section<'_>) -> Option<PathBuf> {
    // A relative path would lead to another file when the node starts in another folder, and SQLite reads
    // `file:` and `:memory:` in another way. An absolute path rules out all three.
    const PATH: &str = "the absolute path of a file, such as /var/lib/kelva/node.db";
    let names_a_file = |path: &PathBuf| {
        let (text, name) = (path.as_os_str().as_encoded_bytes(), path.file_name());
        // The name is the end of the text unless that is `/` or `/.`, which name a folder.
        path.is_absolute()
            && name.is_some_and(|name| text.ends_with(name.as_encoded_bytes()))
            && !text.iter().any(u8::is_ascii_control)
    };
    let path = section.required("path")?.parsed(PATH, names_a_file)?;
    Some(path.value)
}

fn api(section: &Section<'_>) -> Option<Api> {
    let address = section.required("address").and_then(|it| loopback(&it));
    let commands_per_minute = commands_per_minute(section);
    Some(Api {
        address: address?,
        commands_per_minute: commands_per_minute?,
    })
}

/// Port 0 is one that the operating system chooses. Nobody has to find the API again by its port, as a device has to
/// find the node, and the log says which one it is.
fn loopback(field: &Field<'_>) -> Option<SocketAddr> {
    const ADDRESS: &str = "an IP address and a TCP port, such as 127.0.0.1:8080";
    let address: SocketAddr = field.parsed(ADDRESS, |_| true)?.value;
    if !address.ip().is_loopback() {
        field.refuse(Problem::NotLoopback);
        return None;
    }
    Some(address)
}

fn commands_per_minute(section: &Section<'_>) -> Option<NonZeroU32> {
    const KEY: &str = "commands_per_minute";
    if let Some(field) = section.optional(KEY) {
        return NonZeroU32::new(whole(&field, 1..=MOST_COMMANDS_PER_MINUTE)?.value);
    }
    section.apply_default(KEY, COMMANDS_PER_MINUTE.to_string());
    Some(COMMANDS_PER_MINUTE)
}

/// A whole number in `range`, in the type that holds every number of the range.
fn whole<T: TryFrom<i64>>(field: &Field<'_>, range: RangeInclusive<i64>) -> Option<Found<T>> {
    let Found { value, place } = field.integer(range)?;
    Some(Found {
        value: T::try_from(value).ok()?,
        place,
    })
}
