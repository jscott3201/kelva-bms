//! The node's configuration file, and the one check of it.
//!
//! [`check`] turns the bytes of a file into a [`Configuration`], or says everything that is wrong with
//! them. The command `kelva-node --check` and the start of the node both call it, so a file that passes the
//! one passes the other. Beside the file it reads the zone data of the operating system, in the folder that it is given,
//! and nothing else: no store, no network, no device and no other file.
//!
//! So the answer is that of the machine on which it runs. Another one can have other zone data, which has other names.
//!
//! The file decides what the node commands later. So the check errs on the side of refusing:
//!
//! - **A key that the node does not know is refused**, and its value is never shown. A slip of the pen does
//!   not pass for a setting, and no secret can hide in the file.
//! - **Nothing is guessed.** A field that is missing is a finding. The only defaults are the two that the
//!   runtime host note names, for what the flags of a device do to an input, how many commands the API
//!   takes in a minute, and UTC for a site that names no time zone. [`Configuration::defaults`] lists each one that was
//!   applied.
//! - **The crates that take the values have the last word.** The points go through the table of
//!   `kelva-points`, the priorities through its [`LevelTable`], and the bindings through
//!   [`FaultRule::bind`](kelva_runtime::rule::FaultRule::bind). `kelva-faults` says
//!   [whether the journal takes every event](kelva_faults::journal::longest_event_fits) that the rule can have.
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
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use kelva_base::digest::Digest;
use kelva_base::id::{EquipmentId, PointId};
use kelva_base::time_zone::{SystemZones, TimeZone};
use kelva_drivers::bacnet::{DeviceSettings, IpPort, Limits, NetworkSettings};
use kelva_drivers::contract::{PointAddress, PointSource, StationAddress};
use kelva_points::command::LevelTable;
use kelva_points::point::Point;
use kelva_runtime::binding::InputBinding;
use kelva_runtime::rule::FaultRule;

pub use self::document::MAX_BYTES;
pub use self::file::{Unreadable, read_file};
use self::finding::Findings;
pub use self::finding::{Finding, MAX_FINDINGS, Place, Problem, Refused};
use self::section::Context;

/// The most points that a file may have, and the most entries of every other list in it. It bounds the work
/// of the check, and is no promise that a device can be read for so many within the poll interval.
pub const MAX_POINTS: usize = 256;

/// A configuration that is complete and consistent. Only [`check`] makes one.
///
/// Every id in it is of its kind, every reference in it leads to a point or the device of it, every input of
/// the rule has one point that fits, and every point of the allow list can be written. Nothing in it changes
/// while the node runs.
#[derive(Debug)]
pub struct Configuration {
    file: Digest,
    time_zone: TimeZone,
    port: IpPort,
    network: NetworkSettings,
    points: Vec<ConfiguredPoint>,
    rule: Arc<FaultRule>,
    equipment: EquipmentId,
    inputs: Vec<InputBinding>,
    level_table: LevelTable,
    allow_list: Vec<PointId>,
    store: PathBuf,
    api: schema::Api,
    defaults: Vec<AppliedDefault>,
}

/// One point of the file.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfiguredPoint {
    /// Its record for the table of latest values.
    pub point: Point,
    /// Where the driver finds it: the present value of an object of the configured device.
    pub source: PointSource,
}

/// A field that the file does not set, with its default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedDefault {
    /// Where the field would be. The line is that of its table, and 1 when the file does not have the table either.
    pub place: Place,
    /// What the file is taken to say, as it would be written there.
    pub value: String,
}

impl Configuration {
    /// The digest of the bytes of the file that say this, for a record of who decided something in it.
    #[must_use]
    pub const fn file(&self) -> Digest {
        self.file
    }

    /// The time zone that the file names, and `Etc/UTC` when it names none. It has the zone data that the check has chosen.
    ///
    /// The node has one place that says which zone the site has, and only that one asks here.
    #[must_use]
    pub const fn time_zone(&self) -> &TimeZone {
        &self.time_zone
    }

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

    /// The level table, with who confirmed it if somebody has. Without that every write is refused.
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

    /// The loopback address that the API listens on. With port 0 the operating system chooses a port that is free, and
    /// the log says which.
    #[must_use]
    pub const fn api(&self) -> SocketAddr {
        self.api.address
    }

    /// How many commands the API takes in a minute, from all callers together. A release counts for none.
    #[must_use]
    pub const fn commands_per_minute(&self) -> NonZeroU32 {
        self.api.commands_per_minute
    }

    /// Every field that the file does not set and that has a default, in the order of the file.
    #[must_use]
    pub fn defaults(&self) -> &[AppliedDefault] {
        &self.defaults
    }
}

/// Checks the bytes of a configuration file, on a machine whose operating system has its zone data in `zones`. See the
/// [module](self) for what that takes.
///
/// It never panics. Time and memory have a bound, because everything longer than [`MAX_BYTES`] is refused
/// first, and so is a zone file that is longer than any. It loads the rule from the library, which takes some milliseconds.
///
/// # Errors
///
/// [`Refused`], with everything that was found.
pub fn check(file: &[u8], zones: &SystemZones) -> Result<Configuration, Refused> {
    let findings = Findings::new();
    let accepted = run(file, zones, &findings);
    match (findings.into_refused(), accepted) {
        (None, Some(configuration)) => Ok(configuration),
        (Some(refused), _) => Err(refused),
        // Something was refused and nobody said so. The file is not taken all the same.
        (None, None) => Err(Refused {
            findings: vec![Finding {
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
fn run(file: &[u8], zones: &SystemZones, findings: &Findings) -> Option<Configuration> {
    let (document, lines) = document::read(file, findings)?;
    let context = Context {
        lines: &lines,
        findings,
        defaults: RefCell::default(),
    };
    // Of the bytes that are checked here. Nothing reads the file a second time for it.
    let digest = Digest::of(file);
    let read = |section: &section::Section<'_>| schema::read(section, digest, zones);
    let file = section::read_document(&document, &context, read);

    let (points, rule) = references::check(&file, findings);

    let limits = Limits::default();
    whole_file::check(&file, &points, rule.as_deref(), &limits, findings);
    drop(points);

    let defaults = context.defaults.into_inner();
    accepted(digest, file, rule?, limits, defaults)
}

/// Puts the sound parts together. `None` when one is not there.
fn accepted(
    digest: Digest,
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
        file: digest,
        time_zone: file.time_zone?,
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
    Some(ConfiguredPoint { point, source })
}
