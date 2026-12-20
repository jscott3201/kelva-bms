//! The node's configuration file, and the one check of it.
//!
//! [`check`] turns the bytes of a file into a [`Configuration`], or says everything that is wrong with
//! them. The command `kelva-node --check` and the start of the node both call it, so a file that passes the
//! one passes the other. It reads nothing else: no store, no network, no device and no other file.
//!
//! The file decides what the node commands later. So the check errs on the side of refusing:
//!
//! - **A key that the node does not know is refused**, and its value is never shown. A slip of the pen does
//!   not pass for a setting, and no secret can hide in the file.
//! - **Nothing is guessed.** A field that is missing is a finding. The only defaults are the two that the
//!   runtime host note names, for what the flags of a device do to an input, and
//!   [`Configuration::defaults`] lists each one that was applied.
//! - **The crates that take the values have the last word.** The points go through the table of
//!   `kelva-points`, and the bindings through [`FaultRule::bind`](kelva_runtime::rule::FaultRule::bind).
//!
//! # Three passes
//!
//! 1. Each section by itself: its fields, their types and their ranges.
//! 2. Every reference: a point, a device, the rule and its inputs.
//! 3. The file as a whole: addresses, how fresh the inputs of the rule are, and the bindings.
//!
//! Every pass tells all that it finds, and a later one looks at what the earlier ones left sound. A value
//! that was refused is not looked at again, so no finding is only the consequence of another one.
//!
//! # What it cannot see
//!
//! The check knows the file and nothing of the site: whether the device is there, whether a point is the
//! one that its name says, or whether an object takes commands.
//!
//! In v0.1 one file names the points and the bindings as well. They move into the store with v0.2 and the
//! file keeps what one box needs to start (configuration and identity note, "The node settings file is kept
//! small").

mod document;
mod file;
mod finding;
mod level_table;
mod references;
mod schema;
mod section;
mod whole_file;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kelva_base::id::{EquipmentId, PointId};
use kelva_drivers::bacnet::{DeviceSettings, IpPort, Limits, NetworkSettings};
use kelva_drivers::contract::{PointAddress, PointSource, StationAddress};
use kelva_points::point::Point;
use kelva_runtime::binding::InputBinding;
use kelva_runtime::rule::FaultRule;

pub use self::document::MAX_BYTES;
pub use self::file::{Unreadable, read_file};
use self::finding::Findings;
pub use self::finding::{Finding, MAX_FINDINGS, Pass, Place, Problem, Refused, Shown};
pub use self::level_table::{Confirmation, LevelTable};
use self::section::Context;

/// The most points that a file may have, and the most entries of every other list in it. It bounds the work
/// of the check, and is no promise that a device can be read for so many within the poll interval.
pub const MAX_POINTS: usize = 256;

/// A configuration that is complete and consistent. Only [`check`] makes one.
///
/// Every id in it is of its kind, every reference in it leads to a point or the device of it, and every
/// input of the rule has one point that fits. Nothing in it changes while the node runs.
#[derive(Debug)]
pub struct Configuration {
    port: IpPort,
    network: NetworkSettings,
    points: Vec<ConfiguredPoint>,
    rule: Arc<FaultRule>,
    equipment: EquipmentId,
    inputs: Vec<InputBinding>,
    level_table: LevelTable,
    allow_list: Vec<PointId>,
    store: PathBuf,
    api: SocketAddr,
    defaults: Vec<AppliedDefault>,
    same_names: Vec<SameName>,
}

/// One point of the file.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfiguredPoint {
    /// Its record for the table of latest values.
    pub point: Point,
    /// Where the driver finds it: the present value of an object of the configured device.
    pub source: PointSource,
}

/// A field that the file does not set, with the default that a design note names for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedDefault {
    /// Where the field would be. The line is that of its table.
    pub place: Place,
    /// What the file is taken to say.
    pub value: &'static str,
}

/// Two points with one name. That is allowed, since a point is known by its id, and a person may take one
/// for the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SameName {
    /// The name of the later point.
    pub place: Place,
    /// The line of the first point with this name.
    pub first: usize,
}

impl Configuration {
    /// The UDP port of the node on the BACnet/IP network.
    #[must_use]
    pub const fn port(&self) -> IpPort {
        self.port
    }

    /// The network and its one device, with the limits of the driver. The file sets none of the limits:
    /// they are the driver's own.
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

    /// The level table, whose rules have not been checked: see [`LevelTable`].
    #[must_use]
    pub const fn level_table(&self) -> &LevelTable {
        &self.level_table
    }

    /// The points that may be commanded, each once. It may be empty.
    #[must_use]
    pub fn allow_list(&self) -> &[PointId] {
        &self.allow_list
    }

    /// The absolute path of the node store. Nobody looked whether there is a file.
    #[must_use]
    pub fn store(&self) -> &Path {
        &self.store
    }

    /// The loopback address that the API listens on, with a port that is not 0.
    #[must_use]
    pub const fn api(&self) -> SocketAddr {
        self.api
    }

    /// Every field that the file does not set and that has a default, in the order of the file.
    #[must_use]
    pub fn defaults(&self) -> &[AppliedDefault] {
        &self.defaults
    }

    /// The points that have the name of an earlier one.
    #[must_use]
    pub fn same_names(&self) -> &[SameName] {
        &self.same_names
    }
}

/// Checks the bytes of a configuration file. See the [module](self) for what that takes.
///
/// It never panics. Time and memory have a bound, because everything longer than [`MAX_BYTES`] is refused
/// first. It loads the rule from the library, which takes some milliseconds.
///
/// # Errors
///
/// [`Refused`], with everything that was found.
pub fn check(file: &[u8]) -> Result<Configuration, Refused> {
    let findings = Findings::new();
    let accepted = run(file, &findings);
    match (findings.into_refused(), accepted) {
        (None, Some(configuration)) => Ok(configuration),
        (Some(refused), _) => Err(refused),
        // Something was refused and nobody said so. The file is not taken all the same.
        (None, None) => Err(Refused {
            findings: vec![Finding {
                pass: Pass::WholeFile,
                place: Place {
                    line: 1,
                    key: String::new(),
                },
                problem: Problem::Unfinished,
            }],
            more: 0,
        }),
    }
}

/// Runs the passes, and gives the configuration when every part of the file is sound by itself. It counts
/// only when there are no findings.
fn run(file: &[u8], findings: &Findings) -> Option<Configuration> {
    let (document, lines) = document::read(file, findings)?;
    findings.begin(Pass::Schema);
    let context = Context {
        lines: &lines,
        findings,
        defaults: RefCell::default(),
    };
    let file = section::read_document(&document, &context, schema::read);

    findings.begin(Pass::References);
    let (points, rule) = references::check(&file, findings);

    findings.begin(Pass::WholeFile);
    let limits = Limits::default();
    whole_file::check(&file, &points, rule.as_deref(), &limits, findings);
    drop(points);

    accepted(file, rule?, limits, context.defaults.into_inner())
}

/// Puts the sound parts together. `None` when one is not there.
fn accepted(
    file: schema::File,
    rule: Arc<FaultRule>,
    limits: Limits,
    defaults: Vec<AppliedDefault>,
) -> Option<Configuration> {
    let network = file.network?;
    let device = file.device?;
    let rows = file.points?;
    let section = file.rule?;
    // The key was compared with that of the rule.
    section.program_key?;
    Some(Configuration {
        port: IpPort {
            interface: network.interface?.value,
            port: network.port?.value,
            broadcast: network.broadcast?.value,
        },
        network: NetworkSettings {
            network: network.id?.value,
            device: DeviceSettings {
                id: device.id?.value,
                instance: device.instance?.value,
                address: StationAddress::Ip(device.address?.value),
            },
            limits,
        },
        same_names: same_names(&rows),
        points: rows.iter().map(configured).collect::<Option<_>>()?,
        rule,
        equipment: section.equipment?.value,
        inputs: section
            .inputs?
            .value
            .iter()
            .map(whole_file::binding)
            .collect::<Option<_>>()?,
        level_table: file.level_table?,
        allow_list: file.allow_list?.iter().map(|entry| entry.value).collect(),
        store: file.store?,
        api: file.api?,
        defaults,
    })
}

fn configured(row: &schema::PointRow) -> Option<ConfiguredPoint> {
    let point = whole_file::point(row)?;
    let object = row.object.as_ref()?.value;
    let source = PointSource {
        point: point.id,
        device: row.device.as_ref()?.value,
        address: PointAddress::present_value(object.number, row.instance.as_ref()?.value),
    };
    row.is_present_value
        .then_some(ConfiguredPoint { point, source })
}

fn same_names(rows: &[schema::PointRow]) -> Vec<SameName> {
    let mut lines = BTreeMap::new();
    let names = rows.iter().filter_map(|row| row.name.as_ref());
    names
        .filter_map(|name| {
            let first = *lines.entry(name.value.as_str()).or_insert(name.place.line);
            (first != name.place.line).then(|| SameName {
                place: name.place.clone(),
                first,
            })
        })
        .collect()
}
