//! The site as the node runs it, and the passes that hold it together.

use std::sync::Arc;

use kelva_base::id::EquipmentId;
use kelva_base::time_zone::ZoneName;
use kelva_drivers::bacnet::{DeviceSettings, IpPort, Limits, NetworkSettings};
use kelva_drivers::contract::{PointAddress, PointSource, StationAddress};
use kelva_runtime::binding::InputBinding;
use kelva_runtime::rule::FaultRule;

use super::finding::Findings;
use super::schema::{PointRow, Things};
use super::{ConfiguredPoint, references, whole_file};

/// What a site configuration says, and the parts of the node are built from: the network and its device, the points, the
/// rule with what feeds it, and the time zone.
///
/// Every id in it is of its kind, every reference leads to something in it, and every input of the rule has one point that
/// fits. [`check`](super::check) makes one of a file.
#[derive(Debug)]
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
    /// The UDP port of the node on the BACnet/IP network. The broadcast address is the site's. The interface and the port
    /// belong to one box.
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

    /// The points, in the order of the file. Each is collected.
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

    /// What feeds each input of the rule: each one once, in the order of the file.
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

/// Runs the second and the third pass over what the first one left sound, and puts it together: `None` when a part is not
/// there. It counts only when there are no findings.
///
/// This is the one place where a site is checked as a whole.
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
