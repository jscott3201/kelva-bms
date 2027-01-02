//! What a site says, as the rows of a site configuration, and the site that such rows say.
//!
//! The two are each other's inverse, and neither reads a clock, a store or a file. The [records](kelva_model::record)
//! say which field there is and what stands in it, and the tables in [`names`](super::names) how a thing is called.

use std::error::Error;
use std::fmt;
use std::ops::RangeInclusive;
use std::time::Duration;

use kelva_base::id::{Id, Kind as OfAKind};
use kelva_base::settings::SITE_TIME_ZONE;
use kelva_base::time_zone::ZoneName;
use kelva_drivers::bacnet::{DeviceSettings, IpPort, Limits, NetworkSettings};
use kelva_drivers::contract::{PointAddress, PointSource, StationAddress};
use kelva_model::canonical::LARGEST_NUMBER;
use kelva_model::check;
use kelva_model::record::{DEVICE, FAULT_RULE, NETWORK, POINT, RULE_INPUT, Record, SETTING};
use kelva_model::rows::{Fields, RowId, SiteRows};
use kelva_points::point::{Accepts, Kind, Point, PointUnit};
use kelva_runtime::author::Author;
use kelva_runtime::binding::{DeviceFault, InputBinding};
use serde_json::Value;

use super::finding::{At, Findings, Problem, name_of};
use super::names::{
    DEVICE_FAULT, KINDS, OBJECT_TYPES, OUT_OF_SERVICE, PROPERTIES, SCALES, name_in, named, units,
    units_to_state,
};
use super::schema::{
    BROADCAST, DEVICE_ADDRESS, Device, INSTANCES, InputRow, Network, PointRow, Rule, STALE_AFTER,
    STATES, Things, fitting, is_broadcast, is_device, rising,
};
use super::section::{Found, within, words};
use super::site::{BesideTheRows, Site, checked};
use super::{ConfiguredPoint, MAX_POINTS, Refused, answer};

/// The setting that names the time zone of the site.
pub(super) const TIME_ZONE: &str = SITE_TIME_ZONE.key();

/// Every record that says something of a site. A row of another one is refused, so that a record which is new here cannot be
/// passed over in silence.
const OF_A_SITE: [Record; 6] = [NETWORK, DEVICE, POINT, FAULT_RULE, RULE_INPUT, SETTING];

/// A row that nobody can write: the site has something there that no field of the row holds, or two things that are found by
/// the same key. No site that [`check`](super::check) or [`from_rows`] has made has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoRow(RowId);

impl fmt::Display for NoRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: a row cannot say all that the site has here", self.0)
    }
}

impl Error for NoRow {}

/// The rows that say `site`: one for each network, device, point, rule, input of a rule and setting.
///
/// Every value has one spelling, so two files that say the same have equal rows. A default that the file leaves out
/// stands in the row of the input. The time zone has a row only when the site was given one: a file that names none says
/// nothing of the zone that a site has already. Who approved that an input passes a fault is in no row.
///
/// # Errors
///
/// [`NoRow`], with the row that is missing. Nobody may publish the others then: they would take that thing away.
pub fn rows_of(site: &Site) -> Result<SiteRows, NoRow> {
    // Here and below, everything is taken apart by name. A new field does not build until somebody has decided which row
    // says it, or that a site with it has none.
    let Site {
        port,
        network,
        points,
        rule,
        equipment,
        inputs,
        time_zone,
    } = site;
    // The interface and the port belong to one box, and its file says them.
    let IpPort {
        interface: _,
        port: _,
        broadcast,
    } = port;
    let NetworkSettings {
        network,
        device,
        limits,
    } = network;
    let DeviceSettings {
        id: device,
        instance,
        address,
    } = device;

    let mut rows = SiteRows::new();
    let mut add = |record: Record, key: String, fields: Option<Fields>| {
        let record = record.name().to_owned();
        let row = RowId { record, key };
        // A second thing with this key does not take the place of the first one.
        let fields = fields.filter(|_| !rows.contains_key(&row));
        let fields = fields.ok_or_else(|| NoRow(row.clone()))?;
        rows.insert(row, fields);
        Ok(())
    };
    let is_usual = *limits == Limits::default();
    let of_network = is_usual.then(|| fields([("broadcast", text(broadcast))]));
    add(NETWORK, network.to_string(), of_network)?;
    let address = match address {
        StationAddress::Ip(address) => Some(text(address)),
        _ => None,
    };
    let of_device = address.map(|address| {
        fields([
            ("network", text(network)),
            ("instance", (*instance).into()),
            ("address", address),
        ])
    });
    add(DEVICE, device.to_string(), of_device)?;
    for it in points {
        add(POINT, it.point.id.to_string(), point_row(it))?;
    }
    let of_rule = fields([
        ("program_key", text(rule.identity().key)),
        ("equipment", text(equipment)),
    ]);
    add(FAULT_RULE, rule.id().to_owned(), Some(of_rule))?;
    for it in inputs {
        let key = key_of(rule.id(), &it.input);
        add(RULE_INPUT, key, input_row(rule.id(), it))?;
    }
    if let Some(zone) = time_zone {
        let of_zone = fields([("value", text(zone))]);
        add(SETTING, TIME_ZONE.to_owned(), Some(of_zone))?;
    }
    Ok(rows)
}

/// What the row of an input is found by.
fn key_of(rule: &str, input: &str) -> String {
    format!("{rule}/{input}")
}

/// The row that says what feeds this input of the rule.
pub(crate) fn row_of_input(rule: &str, input: &str) -> RowId {
    let record = RULE_INPUT.name().to_owned();
    let key = key_of(rule, input);
    RowId { record, key }
}

/// The fields of a point, or `None` when they would not say all of it.
fn point_row(it: &ConfiguredPoint) -> Option<Fields> {
    let ConfiguredPoint { point, source } = it;
    let Point {
        id,
        name,
        accepts,
        stale_after,
        enabled,
    } = point;
    let PointSource {
        point: read_for,
        device,
        address,
    } = source;
    let PointAddress::Bacnet {
        object_type,
        instance,
        property,
        index: None,
    } = *address
    else {
        return None;
    };
    // A point of a row is collected, is where its own source says, and lasts whole seconds.
    if !enabled || read_for != id || stale_after.subsec_nanos() != 0 {
        return None;
    }
    let object_type = name_in(OBJECT_TYPES, |object| object.number == object_type)?;
    let property = name_in(PROPERTIES, |it| *it == property)?;
    let mut row = fields([
        ("name", text(name.as_str())),
        ("device", text(device)),
        ("object_type", object_type.into()),
        ("object_instance", instance.into()),
        ("property", property.into()),
        ("kind", name_of(point.kind()).into()),
        ("stale_after_seconds", stale_after.as_secs().into()),
    ]);
    match accepts {
        Accepts::Number {
            unit,
            unit_is_stated,
            range,
        } => {
            let range = range.as_ref()?;
            let (key, names) = match unit_is_stated {
                true => ("stated_unit", units_to_state()),
                false => ("unit", units()),
            };
            let name = name_in(&names, |it| *it == unit.map(|unit| unit.unit))?;
            row.extend(fields([
                (key, name.into()),
                ("lowest", number(*range.start())?),
                ("highest", number(*range.end())?),
            ]));
            if let Some(PointUnit { unit: _, scale }) = unit {
                let scale = name_in(SCALES, |it| it == scale)?;
                row.extend(fields([("scale", scale.into())]));
            }
        }
        Accepts::Multistate { range } => {
            let range = range.as_ref()?;
            row.extend(fields([
                ("lowest", (*range.start()).into()),
                ("highest", (*range.end()).into()),
            ]));
        }
        Accepts::Boolean | Accepts::Text => {}
    }
    Some(row)
}

/// The fields of an input, or `None` when they would not say all of it.
fn input_row(rule: &str, it: &InputBinding) -> Option<Fields> {
    // An input of a row has no unit, and the age limit and the range of its point.
    let InputBinding {
        input,
        point,
        point_unit: None,
        unit: None,
        max_age: None,
        range: None,
        device_fault,
        out_of_service,
    } = it
    else {
        return None;
    };
    let reason = match device_fault {
        DeviceFault::Hold => None,
        // Whoever publishes the row approves it.
        DeviceFault::Pass {
            reason,
            approved_by: _,
        } => Some(reason),
    };
    let device_fault = name_in(DEVICE_FAULT, |passes| *passes == reason.is_some())?;
    let out_of_service = name_in(OUT_OF_SERVICE, |does| does == out_of_service)?;
    let mut row = fields([
        ("rule", rule.into()),
        ("input", text(input)),
        ("point", text(point)),
        ("device_fault", device_fault.into()),
        ("out_of_service", out_of_service.into()),
    ]);
    if let Some(reason) = reason {
        row.extend(fields([("device_fault_reason", text(reason.as_str()))]));
    }
    Some(row)
}

fn fields<const N: usize>(fields: [(&str, Value); N]) -> Fields {
    let fields = fields.into_iter();
    fields
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

fn text(value: impl fmt::Display) -> Value {
    value.to_string().into()
}

/// `number` as a revision gives it back: a whole one as a whole number, and zero without a minus. So rows that were read
/// and rows that were made are equal when they say the same. `None` for one that no row can hold.
fn number(number: f64) -> Option<Value> {
    let is_held = number.abs() <= LARGEST_NUMBER;
    is_held.then(|| {
        if number.fract() == 0.0 {
            // Every whole number up to there is one of both types.
            Value::from(number as i64)
        } else {
            Value::from(number)
        }
    })
}

/// The site that `rows` say, beside what the file alone says, or everything that is wrong with it.
///
/// The rows are those of the sections `drivers`, `control` and `settings`. They come out of a store that anybody can have
/// altered, so nothing of them is taken on trust. First they are held against [what is declared](check::of_rows) of them,
/// then each row is read by itself, and then the site has the two passes that a file has. A row of a record that says
/// nothing of a site is refused.
///
/// What the node would run on and a file could not say is refused too, with one exception: the time zone. Its name has the
/// form of one, and nobody has looked whether the zone data of this machine has it, spelled so. Whoever makes a site of the
/// rows and runs on it has to ask that first, as [`check`](super::check) does for a file.
///
/// `approved_by` says who published the row of an input that passes the fault of its device, by the row. That is who
/// approved the pass, and no row says it.
///
/// # Errors
///
/// [`Refused`], with every row that is wrong by its name. No text of a row is in it as it came.
pub fn from_rows(
    rows: &SiteRows,
    beside: &BesideTheRows,
    approved_by: impl Fn(&RowId) -> Author,
) -> Result<Site, Refused> {
    let findings = Findings::new();
    let site = read(rows, beside, &approved_by, &findings);
    answer(findings, site, At::Record("site"))
}

fn read(
    rows: &SiteRows,
    beside: &BesideTheRows,
    approved_by: &dyn Fn(&RowId) -> Author,
    findings: &Findings,
) -> Option<Site> {
    // Before anything is made of them. A file has as many at most.
    for record in [POINT, RULE_INPUT] {
        if of(rows, record, findings).count() > MAX_POINTS {
            let place = At::Record(record.name());
            findings.add(place, Problem::TooMany(MAX_POINTS));
            return None;
        }
    }
    let wrong = check::of_rows(rows);
    if !wrong.is_empty() {
        for it in wrong.first() {
            findings.add(At::Row(it.place.clone()), Problem::NotARow(it.problem));
        }
        findings.left_out(wrong.more());
        return None;
    }
    let is_read = |row: &RowId| OF_A_SITE.iter().any(|it| it.name() == row.record);
    for (row, fields) in rows.iter().filter(|(row, _)| !is_read(row)) {
        let row = Row {
            row,
            fields,
            findings,
        };
        findings.add(row.at(None), Problem::NotOfASite);
    }

    let network = the_one(rows, NETWORK, findings);
    let device = the_one(rows, DEVICE, findings);
    let rule = the_one(rows, FAULT_RULE, findings);
    let inputs = of(rows, RULE_INPUT, findings).map(|row| input(&row, approved_by));
    let things = Things {
        called: "the site configuration",
        network: network.map(|row| Network {
            id: row.id(),
            interface: Some(beside.interface.clone()),
            port: Some(beside.port.clone()),
            broadcast: row.parsed("broadcast", BROADCAST, is_broadcast),
        }),
        device: device.map(|row| Device {
            id: row.id(),
            instance: row.whole("instance", INSTANCES),
            address: row.parsed("address", DEVICE_ADDRESS, is_device),
        }),
        points: Some(of(rows, POINT, findings).map(|row| point(&row)).collect()),
        rule: rule.map(|row| Rule {
            library_id: Some(row.found(row.row.key.clone())),
            program_key: row.read("program_key", |text| Ok(text.to_owned())),
            equipment: row.read("equipment", |text| text.parse().map_err(Problem::NotAnId)),
            inputs: Some(row.found(inputs.collect())),
        }),
        allow_list: Some(beside.allow_list.clone()),
    };
    let zone = time_zone(rows, findings);
    checked(&things, zone, findings)
}

fn of<'a>(
    rows: &'a SiteRows,
    record: Record,
    findings: &'a Findings,
) -> impl Iterator<Item = Row<'a>> {
    let rows = rows
        .iter()
        .filter(move |(row, _)| row.record == record.name());
    rows.map(move |(row, fields)| Row {
        row,
        fields,
        findings,
    })
}

/// The one row of a record of which the node runs one.
fn the_one<'a>(rows: &'a SiteRows, record: Record, findings: &'a Findings) -> Option<Row<'a>> {
    let mut rows = of(rows, record, findings);
    let Some(first) = rows.next() else {
        findings.add(At::Record(record.name()), Problem::Missing);
        return None;
    };
    let mut is_alone = true;
    for other in rows {
        findings.add(other.at(None), Problem::OnlyOne(first.at(None)));
        is_alone = false;
    }
    is_alone.then_some(first)
}

/// The time zone of the site, and a finding for every setting that the node does not have.
fn time_zone(rows: &SiteRows, findings: &Findings) -> Option<ZoneName> {
    let mut zone = None;
    for row in of(rows, SETTING, findings) {
        if row.row.key == TIME_ZONE {
            zone = row.read("value", |text| {
                ZoneName::new(text).map_err(Problem::NotAZoneName)
            });
        } else {
            findings.add(row.at(None), Problem::NoSuchSetting);
        }
    }
    zone.map(|it| it.value)
}

fn point(row: &Row<'_>) -> PointRow {
    let object = row.one_of("object_type", OBJECT_TYPES);
    let kind = row.one_of("kind", KINDS);
    let (object, kind) = fitting(object, kind, row.findings);
    let stale_after = row.whole("stale_after_seconds", STALE_AFTER);
    PointRow {
        id: row.id(),
        name: row.read("name", words),
        device: row.read("device", |text| text.parse().map_err(Problem::NotAnId)),
        object,
        instance: row.whole("object_instance", INSTANCES),
        property: row.one_of("property", PROPERTIES),
        accepts: kind.and_then(|kind| accepts(row, kind)),
        stale_after: stale_after.map(|Found { value, place }| Found {
            value: Duration::from_secs(value),
            place,
        }),
    }
}

fn accepts(row: &Row<'_>, kind: Kind) -> Option<Accepts> {
    match kind {
        Kind::Number => {
            let unit = unit(row);
            let range = range(row, |field| row.number(field));
            let (unit, unit_is_stated) = unit?;
            Some(Accepts::Number {
                unit,
                unit_is_stated,
                range: Some(range?),
            })
        }
        Kind::Multistate => {
            row.forbid(&["unit", "stated_unit", "scale"], "`kind = \"multistate\"`");
            let range = range(row, |field| row.whole(field, STATES))?;
            Some(Accepts::Multistate { range: Some(range) })
        }
        Kind::Boolean => {
            row.forbid(OF_NUMBERS, "`kind = \"boolean\"`");
            Some(Accepts::Boolean)
        }
        Kind::Text => {
            row.forbid(OF_NUMBERS, "`kind = \"text\"`");
            Some(Accepts::Text)
        }
    }
}

/// The fields that only a point with numbers can have.
const OF_NUMBERS: &[&str] = &["unit", "stated_unit", "scale", "lowest", "highest"];

/// The unit of a number, which is `None` for one that has none, and whether it is stated for a device that does not say one.
/// All of it is `None` for a mistake, and a row that has both keys is one. The declarations look at each field by itself.
///
/// Whoever needs the unit of a point from its row asks here. Read from `unit` alone, a point with a statement would count as
/// one without a unit, which takes every number.
fn unit(row: &Row<'_>) -> Option<(Option<PointUnit>, bool)> {
    let is_stated = row.fields.contains_key("stated_unit");
    let unit = if is_stated {
        if row.fields.contains_key("unit") {
            row.forbid(&["stated_unit"], "`unit`");
            return None;
        }
        row.one_of("stated_unit", &units_to_state())?
    } else {
        row.one_of("unit", &units())?
    };
    let Some(unit) = unit.value else {
        row.forbid(&["scale"], "`unit = \"none\"`");
        return Some((None, is_stated));
    };
    let scale = row.needed("scale", "a unit")?;
    let scale = row.one_of(scale, SCALES)?.value;
    Some((Some(PointUnit { unit, scale }), is_stated))
}

fn range<T: PartialOrd>(
    row: &Row<'_>,
    read: impl Fn(&'static str) -> Option<Found<T>>,
) -> Option<RangeInclusive<T>> {
    let (lowest, highest) = (read("lowest"), read("highest"));
    let rising = rising(lowest?.value, highest?.value);
    if rising.is_none() {
        row.findings.add(row.at(Some("lowest")), Problem::NotARange);
    }
    rising
}

fn input(row: &Row<'_>, approved_by: &dyn Fn(&RowId) -> Author) -> InputRow {
    const REASON: &str = "device_fault_reason";
    let device_fault = match row.one_of("device_fault", DEVICE_FAULT).map(|it| it.value) {
        Some(true) => {
            let reason = row.needed(REASON, "`device_fault = \"pass\"`");
            let reason = reason.and_then(|field| row.read(field, words));
            reason.map(|reason| DeviceFault::Pass {
                reason: reason.value,
                approved_by: approved_by(row.row),
            })
        }
        Some(false) => {
            row.forbid(&[REASON], "`device_fault = \"hold\"`");
            Some(DeviceFault::Hold)
        }
        None => None,
    };
    let out_of_service = row.one_of("out_of_service", OUT_OF_SERVICE);
    InputRow {
        input: row.read("input", |text| Ok(text.to_owned())),
        point: row.read("point", |text| text.parse().map_err(Problem::NotAnId)),
        device_fault,
        out_of_service: out_of_service.map(|it| it.value),
    }
}

/// A row of which every field is declared and has the type of its declaration. What it means is left to read.
struct Row<'a> {
    row: &'a RowId,
    fields: &'a Fields,
    findings: &'a Findings,
}

impl Row<'_> {
    /// The row, or a field of it.
    fn at(&self, field: Option<&str>) -> At {
        At::Row(check::Place {
            row: self.row.clone(),
            field: field.map(str::to_owned),
        })
    }

    /// `value` as one that was found by what the row is found by.
    fn found<T>(&self, value: T) -> Found<T> {
        let place = self.at(None);
        Found { value, place }
    }

    fn checked<T>(&self, field: Option<&str>, value: Result<T, Problem>) -> Option<Found<T>> {
        let place = self.at(field);
        match value {
            Ok(value) => Some(Found { value, place }),
            Err(problem) => {
                self.findings.add(place, problem);
                None
            }
        }
    }

    /// The id that the row is found by.
    fn id<K: OfAKind>(&self) -> Option<Found<Id<K>>> {
        self.checked(None, self.row.key.parse().map_err(Problem::NotAnId))
    }

    /// What `read` makes of the text in this field.
    fn read<T>(
        &self,
        field: &str,
        read: impl FnOnce(&str) -> Result<T, Problem>,
    ) -> Option<Found<T>> {
        let value = self.fields.get(field).ok_or(Problem::Missing);
        let text = value.and_then(|it| it.as_str().ok_or(WRONG_TYPE));
        self.checked(Some(field), text.and_then(read))
    }

    fn one_of<T: Copy>(&self, field: &str, table: &[(&'static str, T)]) -> Option<Found<T>> {
        self.read(field, |text| named(table, text))
    }

    fn parsed<T: std::str::FromStr>(
        &self,
        field: &str,
        expected: &'static str,
        is_usable: impl FnOnce(&T) -> bool,
    ) -> Option<Found<T>> {
        self.read(field, |text| {
            let value = text.parse().ok().filter(is_usable);
            value.ok_or(Problem::WrongForm(expected))
        })
    }

    fn number(&self, field: &str) -> Option<Found<f64>> {
        let value = self.fields.get(field).ok_or(Problem::Missing);
        let value = value.and_then(|it| it.as_f64().ok_or(WRONG_TYPE));
        self.checked(Some(field), value)
    }

    /// A whole number in `range`, in the type that holds every number of the range.
    fn whole<T: TryFrom<i64>>(&self, field: &str, range: RangeInclusive<i64>) -> Option<Found<T>> {
        let Found { value, place } = self.number(field)?;
        // Every number of a row is one of both types when it is whole.
        let whole = (value.fract() == 0.0).then_some(value as i64);
        let value = within(whole, &range).map(T::try_from);
        let Found { value, .. } = self.checked(Some(field), value)?;
        Some(Found {
            value: value.ok()?,
            place,
        })
    }

    /// The name of this field when the row has it, which something else in the row calls for.
    fn needed(&self, field: &'static str, by: &'static str) -> Option<&'static str> {
        let is_there = self.fields.contains_key(field).then_some(field);
        let is_there = is_there.ok_or(Problem::NeededBy(by));
        self.checked(Some(field), is_there).map(|it| it.value)
    }

    /// Refuses each of these fields that the row has, because it says nothing beside `what`.
    fn forbid(&self, fields: &[&str], what: &'static str) {
        for field in fields.iter().filter(|it| self.fields.contains_key(**it)) {
            self.findings
                .add(self.at(Some(field)), Problem::NotWith(what));
        }
    }
}

/// What the declarations have ruled out already.
const WRONG_TYPE: Problem = Problem::NotARow(check::Problem::WrongType);

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::net::Ipv4Addr;
    use std::sync::Arc;
    use std::time::UNIX_EPOCH;

    use kelva_base::id::kind;
    use kelva_points::text::FieldText;
    use kelva_runtime::rule::FaultRule;

    use super::*;

    fn id<K: OfAKind>() -> Id<K> {
        Id::mint(UNIX_EPOCH, [1; 10]).unwrap()
    }

    fn sound() -> Site {
        let bundle = open_control_library::bundle("AHU-0039").unwrap();
        let point = Point {
            id: id(),
            name: FieldText::new("Supply air temperature"),
            accepts: Accepts::Number {
                unit: None,
                unit_is_stated: false,
                range: Some(0.0..=1.0),
            },
            stale_after: Duration::from_secs(60),
            enabled: true,
        };
        let source = PointSource {
            point: point.id,
            device: id(),
            address: PointAddress::present_value(0, 3),
        };
        Site {
            port: IpPort {
                interface: Ipv4Addr::new(192, 0, 2, 10),
                port: 47_808,
                broadcast: Ipv4Addr::new(192, 0, 2, 255),
            },
            network: NetworkSettings {
                network: id(),
                device: DeviceSettings {
                    id: id(),
                    instance: 1001,
                    address: StationAddress::Ip("192.0.2.20:47808".parse().unwrap()),
                },
                limits: Limits::default(),
            },
            inputs: vec![InputBinding::new("Fan", point.id)],
            points: vec![ConfiguredPoint { point, source }],
            rule: Arc::new(FaultRule::load(bundle).unwrap()),
            equipment: id(),
            time_zone: None,
        }
    }

    /// No file says one of these. A later build could, and a row that leaves it out would give another site back.
    #[test]
    fn a_site_with_something_that_no_row_holds_gives_no_rows_and_says_which() {
        type Alter = fn(&mut Site);
        const NETWORK: &[Alter] = &[|it| it.network.limits.requests_per_second += 1];
        const DEVICE: &[Alter] = &[|it| it.network.device.address = StationAddress::Mac(vec![7])];
        const fn bacnet(object_type: u16, property: u32, index: Option<u32>) -> PointAddress {
            PointAddress::Bacnet {
                object_type,
                instance: 3,
                property,
                index,
            }
        }
        const fn number(range: Option<RangeInclusive<f64>>) -> Accepts {
            Accepts::Number {
                unit: None,
                unit_is_stated: false,
                range,
            }
        }
        const POINT: &[Alter] = &[
            |it| it.points[0].point.enabled = false,
            |it| it.points[0].point.stale_after = Duration::from_millis(1_500),
            |it| it.points[0].source.point = Id::mint(UNIX_EPOCH, [2; 10]).unwrap(),
            |it| it.points.push(it.points[0].clone()),
            |it| it.points[0].source.address = bacnet(8, 85, None),
            |it| it.points[0].source.address = bacnet(0, 77, None),
            |it| it.points[0].source.address = bacnet(0, 85, Some(1)),
            |it| it.points[0].point.accepts = number(None),
            |it| it.points[0].point.accepts = number(Some(f64::NAN..=1.0)),
            |it| it.points[0].point.accepts = number(Some(0.0..=3.4e38)),
            |it| it.points[0].point.accepts = Accepts::Multistate { range: None },
        ];
        const CELSIUS: Option<PointUnit> = Some(PointUnit {
            unit: kelva_points::point::Unit::DegreesCelsius,
            scale: kelva_points::point::Scale::Absolute,
        });
        const INPUT: &[Alter] = &[
            |it| it.inputs[0].unit = CELSIUS,
            |it| it.inputs[0].point_unit = CELSIUS,
            |it| it.inputs[0].max_age = Some(Duration::from_secs(14)),
            |it| it.inputs[0].range = Some(0.0..=1.0),
            |it| it.inputs.push(it.inputs[0].clone()),
        ];
        let missing = |alter: Alter| {
            let mut site = sound();
            alter(&mut site);
            rows_of(&site).err().map(|it| it.to_string())
        };
        assert_eq!(missing(|_| ()), None);
        for (row, alterations) in [
            (format!("network \"{}\"", id::<kind::Network>()), NETWORK),
            (format!("device \"{}\"", id::<kind::Device>()), DEVICE),
            (format!("point \"{}\"", id::<kind::Point>()), POINT),
            ("rule_input \"AHU-0039/Fan\"".to_owned(), INPUT),
        ] {
            let expected = format!("{row}: a row cannot say all that the site has here");
            for (at, alter) in alterations.iter().enumerate() {
                assert_eq!(missing(*alter).as_ref(), Some(&expected), "{at}");
            }
        }
    }
}
