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
use kelva_points::point::{Accepts, Kind, PointUnit};
use kelva_points::text::FieldText;
use kelva_runtime::author::Author;
use kelva_runtime::binding::{DeviceFault, OutOfService};
use kelva_runtime::snapshot::LONGEST_SILENCE;

use super::finding::{At, Findings, Place, Problem};
use super::level_table;
use super::names::{
    DEVICE_FAULT, KINDS, OBJECT_TYPES, OUT_OF_SERVICE, ObjectType, PROPERTIES, SCALES, units,
    units_to_state,
};
use super::section::{Field, Found, Section, is_one_station};

/// The instances that a BACnet object, and so a device, can have. The driver has the same limit.
pub(super) const INSTANCES: RangeInclusive<i64> = 0..=4_194_302;

/// The stale-after of a point, in seconds. The longest is three missed reads at the slowest of the poll classes that the
/// driver binding note proposes, which is 5 minutes. A stored state of a fault rule has room for no longer one.
pub(super) const STALE_AFTER: RangeInclusive<i64> = 1..=LONGEST_SILENCE.as_secs() as i64;

/// The numbers that a state of a point can have.
pub(super) const STATES: RangeInclusive<i64> = 1..=u32::MAX as i64;

/// What the address of a device looks like.
pub(super) const DEVICE_ADDRESS: &str =
    "the IPv4 address and the UDP port of one device, such as 192.0.2.20:47808";

/// What the broadcast address of a network looks like.
pub(super) const BROADCAST: &str = "the IPv4 broadcast address of the network, such as 192.0.2.255";

/// The most commands in a minute that a file can ask for. The ledger keeps about a kilobyte of each for good, so
/// a program that asks without end makes most of a gigabyte a day with this many.
const MOST_COMMANDS_PER_MINUTE: i64 = 600;

/// All sections of the file. `None` is one that is missing or is no table.
pub(super) struct File {
    pub(super) time_zone: Option<Zone>,
    pub(super) things: Things,
    pub(super) level_table: Option<LevelTable>,
    pub(super) store: Option<PathBuf>,
    pub(super) api: Option<Api>,
}

/// What the second and the third pass look at. The file says all of it. With the rows of a site configuration the file
/// says the interface and the port of the network and the allow list, and the rows say the rest.
pub(super) struct Things {
    /// What it was read from, for a person.
    pub(super) called: &'static str,
    pub(super) network: Option<Network>,
    pub(super) device: Option<Device>,
    pub(super) points: Option<Vec<PointRow>>,
    pub(super) rule: Option<Rule>,
    /// The points that may be commanded. An entry that is no id is left out.
    pub(super) allow_list: Option<Vec<Found<PointId>>>,
}

pub(super) struct Zone {
    pub(super) zone: TimeZone,
    /// Whether the file names it. If not, it is the default.
    pub(super) is_named: bool,
}

pub(super) struct Network {
    pub(super) id: Option<Found<NetworkId>>,
    pub(super) interface: Option<Found<Ipv4Addr>>,
    pub(super) port: Option<Found<u16>>,
    pub(super) broadcast: Option<Found<Ipv4Addr>>,
}

pub(super) struct Device {
    pub(super) id: Option<Found<DeviceId>>,
    pub(super) instance: Option<Found<u32>>,
    pub(super) address: Option<Found<SocketAddrV4>>,
}

#[derive(Default)]
pub(super) struct PointRow {
    pub(super) id: Option<Found<PointId>>,
    pub(super) name: Option<Found<FieldText>>,
    pub(super) device: Option<Found<DeviceId>>,
    pub(super) object: Option<Found<ObjectType>>,
    pub(super) instance: Option<Found<u32>>,
    /// The number of the property in the protocol.
    pub(super) property: Option<Found<u32>>,
    pub(super) accepts: Option<Accepts>,
    pub(super) stale_after: Option<Found<Duration>>,
}

pub(super) struct Rule {
    pub(super) library_id: Option<Found<String>>,
    pub(super) program_key: Option<Found<String>>,
    pub(super) equipment: Option<Found<EquipmentId>>,
    pub(super) inputs: Option<Found<Vec<InputRow>>>,
}

#[derive(Default)]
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
        things: Things {
            called: "the file",
            network: network.and_then(|field| field.table(self::network)),
            device: device.and_then(|field| field.table(self::device)),
            points: points.and_then(|field| self::points(&field)),
            rule: rule.and_then(|field| field.table(|section| self::rule(section, digest))),
            allow_list: allow_list.and_then(|field| field.table(self::allow_list)?),
        },
        level_table: level_table.and_then(|field| field.table(level_table::read)?),
        store: store.and_then(|field| field.table(self::store)?),
        api: api.and_then(|field| field.table(self::api)?),
    }
}

fn time_zone(section: &Section<'_>, zones: &SystemZones) -> Option<Zone> {
    const KEY: &str = "time_zone";
    match section.optional(KEY) {
        Some(field) => Some(Zone {
            zone: field.time_zone(zones)?.value,
            is_named: true,
        }),
        None => Some(utc(section, KEY, zones)),
    }
}

/// The time zone of a site that names none, by `key` in this table. That of the operating system is not asked: whoever
/// set up the machine may have had another place in mind, or none.
fn utc(section: &Section<'_>, key: &'static str, zones: &SystemZones) -> Zone {
    let zone = choose_utc(zones);
    section.apply_default(key, format!("{:?}", zone.name().as_str()));
    let is_named = false;
    Zone { zone, is_named }
}

fn network(section: &Section<'_>) -> Network {
    const STATION: &str = "the IPv4 address of one interface of this machine, such as 192.0.2.10";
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
    Device {
        id: section.required("id").and_then(|field| field.id()),
        instance: section
            .required("instance")
            .and_then(|field| whole(&field, INSTANCES)),
        address: section
            .required("address")
            .and_then(|field| field.parsed(DEVICE_ADDRESS, is_device)),
    }
}

/// Whether a broadcast can go there.
pub(super) fn is_broadcast(address: &Ipv4Addr) -> bool {
    is_one_station(*address) || address.is_broadcast()
}

/// Whether one device can be there.
pub(super) fn is_device(address: &SocketAddrV4) -> bool {
    is_one_station(*address.ip()) && address.port() != 0
}

fn points(field: &Field<'_>) -> Option<Vec<PointRow>> {
    let list = field.list()?;
    // An entry that is no table has no id, and counts as a point all the same.
    let rows = list.iter().map(|entry| entry.table(point));
    Some(rows.map(Option::unwrap_or_default).collect())
}

fn point(section: &Section<'_>) -> PointRow {
    let id = section.required("id").and_then(|field| field.id());
    let name = section.required("name").and_then(|field| field.words());
    let device = section.required("device").and_then(|field| field.id());
    let object = section
        .required("object_type")
        .and_then(|field| field.one_of(OBJECT_TYPES));
    let instance = section
        .required("object_instance")
        .and_then(|field| whole(&field, INSTANCES));
    let property = section
        .required("property")
        .and_then(|field| field.one_of(PROPERTIES));
    let kind = section
        .required("kind")
        .and_then(|field| field.one_of(KINDS));
    let (object, kind) = fitting(object, kind, section.context.findings);
    let stale_after = section
        .required("stale_after_seconds")
        .and_then(|field| whole(&field, STALE_AFTER));
    PointRow {
        id,
        name,
        device,
        object,
        instance,
        property,
        accepts: accepts(section, kind),
        stale_after: stale_after.map(|Found { value, place }| Found {
            value: Duration::from_secs(value),
            place,
        }),
    }
}

/// The type of the object and the kind of the point, when an object of the type has values of the kind.
pub(super) fn fitting(
    object: Option<Found<ObjectType>>,
    kind: Option<Found<Kind>>,
    findings: &Findings,
) -> (Option<Found<ObjectType>>, Option<Kind>) {
    if let (Some(object), Some(kind)) = (&object, &kind)
        && object.value.kind != kind.value
    {
        findings.add(&kind.place, Problem::KindOfObject(object.value.kind));
        // One of the two is wrong, and nobody knows which. So nothing is told that follows from either.
        return (None, None);
    }
    (object, kind.map(|found| found.value))
}

/// The values that a point of this kind takes: its unit, and the lowest and the highest that can be true.
fn accepts(section: &Section<'_>, kind: Option<Kind>) -> Option<Accepts> {
    match kind {
        Some(Kind::Number) => {
            let unit = unit(section);
            let range = range(section, |field| field.number());
            let (unit, unit_is_stated) = unit?;
            Some(Accepts::Number {
                unit,
                unit_is_stated,
                range: Some(range?),
            })
        }
        Some(Kind::Multistate) => {
            for key in ["unit", "stated_unit", "scale"] {
                section.forbid(key, "`kind = \"multistate\"`");
            }
            let range = range(section, |field| whole(field, STATES));
            Some(Accepts::Multistate {
                range: Some(range?),
            })
        }
        Some(Kind::Boolean) => {
            for key in ["unit", "stated_unit", "scale", "range"] {
                section.forbid(key, "`kind = \"boolean\"`");
            }
            Some(Accepts::Boolean)
        }
        Some(Kind::Text) => {
            for key in ["unit", "stated_unit", "scale", "range"] {
                section.forbid(key, "`kind = \"text\"`");
            }
            Some(Accepts::Text)
        }
        None => {
            // They are keys of a point all the same.
            for key in ["unit", "stated_unit", "scale", "range"] {
                section.optional(key);
            }
            None
        }
    }
}

/// The unit of a number, which is `None` for one that the file says has none, and whether the file states it for a device that
/// does not say one. All of it is `None` for a mistake.
///
/// `stated_unit` stands in place of `unit`. Only this knows the two keys, so a point with a statement never counts as one
/// without a unit, which would take every number.
fn unit(section: &Section<'_>) -> Option<(Option<PointUnit>, bool)> {
    let (read, stated) = (section.optional("unit"), section.optional("stated_unit"));
    let unit = match (&read, &stated) {
        (Some(_), Some(stated)) => {
            stated.refuse(Problem::NotWith("`unit`"));
            None
        }
        (None, Some(stated)) => stated.one_of(&units_to_state()),
        (_, None) => section
            .required("unit")
            .and_then(|field| field.one_of(&units())),
    };
    let Some(unit) = unit else {
        section.optional("scale");
        return None;
    };
    let unit = if let Some(unit) = unit.value {
        let scale = section.needed("scale", "a unit")?.one_of(SCALES)?.value;
        Some(PointUnit { unit, scale })
    } else {
        section.forbid("scale", "`unit = \"none\"`");
        None
    };
    Some((unit, stated.is_some()))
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
    let rising = rising(lowest?.value, highest?.value);
    if rising.is_none() {
        field.refuse(Problem::NotARange);
    }
    rising
}

/// The range from the one to the other, when the first is below the second.
pub(super) fn rising<T: PartialOrd>(lowest: T, highest: T) -> Option<RangeInclusive<T>> {
    (lowest < highest).then_some(lowest..=highest)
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
            place: At::File(Place {
                line: section.place.line,
                key: field.place.key,
            }),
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
        Some(field) => field.one_of(DEVICE_FAULT),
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
        return Some(field.one_of(OUT_OF_SERVICE)?.value);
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
