//! The site as the node runs it, out of whatever says it, and the passes that hold it together.

use std::fmt;
use std::net::Ipv4Addr;
use std::sync::Arc;

use kelva_base::id::{EquipmentId, PointId};
use kelva_base::time_zone::ZoneName;
use kelva_drivers::bacnet::{DeviceSettings, IpPort, Limits, NetworkSettings};
use kelva_drivers::contract::{PointAddress, PointSource, StationAddress};
use kelva_runtime::binding::InputBinding;
use kelva_runtime::rule::FaultRule;

use super::finding::Findings;
use super::schema::{PointRow, Things};
use super::section::Found;
use super::{ConfiguredPoint, references, whole_file};

/// What a site configuration says, and the parts of the node are built from: the network and its device, the points, the
/// rule with what feeds it, and the time zone.
///
/// Every id in it is of its kind, every reference leads to something in it, every input of the rule has one point that
/// fits. [`check`](super::check) makes one of a file and [`from_rows`](super::from_rows) one of the rows of a revision,
/// and both ask the same checks. Its debug form has no name and no reason that a person has written.
#[derive(Clone)]
pub struct Site {
    pub(super) port: IpPort,
    pub(super) network: NetworkSettings,
    pub(super) points: Vec<ConfiguredPoint>,
    pub(super) rule: Arc<FaultRule>,
    pub(super) equipment: EquipmentId,
    pub(super) inputs: Vec<InputBinding>,
    pub(super) time_zone: Option<ZoneName>,
}

impl Site {
    /// The UDP port of the node on the BACnet/IP network. The broadcast address is the site's, and the interface and the
    /// port are always those of the file: they belong to one box.
    #[must_use]
    pub const fn port(&self) -> IpPort {
        self.port
    }

    /// The network and its one device, with the limits of the driver. Nobody sets one of the limits: they are the
    /// driver's own.
    #[must_use]
    pub const fn network(&self) -> &NetworkSettings {
        &self.network
    }

    /// The points, each of which is collected: in the order of the file, or of their ids when they come from rows.
    #[must_use]
    pub fn points(&self) -> &[ConfiguredPoint] {
        &self.points
    }

    /// The fault rule, loaded from the library of this build.
    #[must_use]
    pub const fn rule(&self) -> &Arc<FaultRule> {
        &self.rule
    }

    /// The piece of equipment that the rule watches.
    #[must_use]
    pub const fn equipment(&self) -> EquipmentId {
        self.equipment
    }

    /// What feeds each input of the rule: each one once, in the order of the file, or of their names when they come from
    /// rows.
    #[must_use]
    pub fn inputs(&self) -> &[InputBinding] {
        &self.inputs
    }

    /// The name of the time zone that the site was given, or `None` when it was given none. Nobody has looked whether the
    /// zone data of this machine has it.
    #[must_use]
    pub const fn time_zone(&self) -> Option<&ZoneName> {
        self.time_zone.as_ref()
    }
}

impl fmt::Debug for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Each field stands here, so whoever adds one decides whether it can be shown.
        let Self {
            port,
            network,
            points,
            rule,
            equipment,
            inputs,
            time_zone,
        } = self;
        let points: Vec<_> = points.iter().map(|it| it.point.id).collect();
        let inputs: Vec<_> = inputs.iter().map(|it| (&it.input, it.point)).collect();
        f.debug_struct("Site")
            .field("port", port)
            .field("network", network)
            .field("points", &points)
            .field("rule", &rule.id())
            .field("equipment", equipment)
            .field("inputs", &inputs)
            .field("time_zone", time_zone)
            .finish_non_exhaustive()
    }
}

/// What the file alone says and the checks of a site need beside its rows, each with its line: the address and the port
/// of the node, and the points that may be commanded. Only [`check`](super::check) makes one.
#[derive(Clone)]
pub struct BesideTheRows {
    pub(super) interface: Found<Ipv4Addr>,
    pub(super) port: Found<u16>,
    pub(super) allow_list: Vec<Found<PointId>>,
}

impl BesideTheRows {
    /// That of a file. `None` when a part of it is not sound.
    pub(super) fn of(things: &Things) -> Option<Self> {
        let network = things.network.as_ref()?;
        Some(Self {
            interface: network.interface.clone()?,
            port: network.port.clone()?,
            allow_list: things.allow_list.clone()?,
        })
    }
}

/// Without the lines.
impl fmt::Debug for BesideTheRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let allow_list: Vec<_> = self.allow_list.iter().map(|it| it.value).collect();
        f.debug_struct("BesideTheRows")
            .field("interface", &self.interface.value)
            .field("port", &self.port.value)
            .field("allow_list", &allow_list)
            .finish()
    }
}

/// Runs the second and the third pass over what the first one left sound, and puts it together: `None` when a part is not
/// there. It counts only when there are no findings.
///
/// This is the one place where a site is checked as a whole, whether a file says it or the rows of a revision.
pub(super) fn checked(
    things: &Things,
    time_zone: Option<ZoneName>,
    findings: &Findings,
) -> Option<Site> {
    let limits = Limits::default();
    let (points, rule) = references::check(things, findings);
    whole_file::check(things, &points, rule.as_deref(), &limits, findings);

    let network = things.network.as_ref()?;
    let device = things.device.as_ref()?;
    let section = things.rule.as_ref()?;
    // The key was compared with that of the rule.
    section.program_key.as_ref()?;
    let points = things.points.as_ref()?.iter().map(configured);
    let inputs = section.inputs.as_ref()?.value.iter();
    Some(Site {
        port: IpPort {
            interface: network.interface.as_ref()?.value,
            port: network.port.as_ref()?.value,
            broadcast: network.broadcast.as_ref()?.value,
        },
        network: NetworkSettings {
            network: network.id.as_ref()?.value,
            device: DeviceSettings {
                id: device.id.as_ref()?.value,
                instance: device.instance.as_ref()?.value,
                address: StationAddress::Ip(device.address.as_ref()?.value),
            },
            limits,
        },
        points: points.collect::<Option<_>>()?,
        rule: rule?,
        equipment: section.equipment.as_ref()?.value,
        inputs: inputs.map(whole_file::binding).collect::<Option<_>>()?,
        time_zone,
    })
}

fn configured(row: &PointRow) -> Option<ConfiguredPoint> {
    let point = whole_file::point(row)?;
    let object = row.object.as_ref()?.value;
    let source = PointSource {
        point: point.id,
        device: row.device.as_ref()?.value,
        address: PointAddress::Bacnet {
            object_type: object.number,
            instance: row.instance.as_ref()?.value,
            property: row.property.as_ref()?.value,
            index: None,
        },
    };
    Some(ConfiguredPoint { point, source })
}
