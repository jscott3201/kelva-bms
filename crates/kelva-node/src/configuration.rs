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
//! # The site, as rows
//!
//! What the file says of the [`Site`] is a site configuration, with one [row](kelva_model::record) for each network,
//! device, point, rule, input of a rule and setting. [`rows_of`] gives the rows of a site, and [`from_rows`] makes the
//! site of the rows again. The rows have the second and the third pass of the file, by the same code: a finding names a
//! row there and a line here.
//!
//! [`Wanted`] says what a head becomes when a start publishes the file on it.
//!
//! # What it cannot see
//!
//! The check knows the file and nothing of the site: whether the device is there, whether a point is the
//! one that its name says, or whether an object takes commands.
//!
//! In v0.1 one file names the points and the bindings as well. They move into the store with v0.2 and the
//! file keeps what one box needs to start (configuration and identity note, "The node settings file is kept
//! small").

mod basis;
mod document;
mod file;
mod finding;
mod level_table;
mod names;
mod references;
mod rows;
mod schema;
mod section;
mod site;
mod wanted;
mod whole_file;

use std::cell::RefCell;
use std::fmt;
use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use kelva_base::digest::Digest;
use kelva_base::id::PointId;
use kelva_base::time_zone::{SystemZones, TimeZone};
use kelva_drivers::contract::PointSource;
use kelva_points::command::LevelTable;
use kelva_points::point::Point;

pub use self::basis::binding_basis;
pub use self::document::MAX_BYTES;
pub use self::file::{Unreadable, read_file};
use self::finding::Findings;
pub use self::finding::{At, Finding, MAX_FINDINGS, Place, Problem, Refused};
pub(crate) use self::rows::row_of_input;
pub use self::rows::{NoRow, from_rows, rows_of};
use self::section::Context;
pub use self::site::{BesideTheRows, Site};
pub use self::wanted::{IgnoredZone, NoChange, NotWanted, Wanted, time_zone_row};

/// The most points that a file may have, and the most entries of every other list in it. It bounds the work
/// of the check, and is no promise that a device can be read for so many within the poll interval.
pub const MAX_POINTS: usize = 256;

/// A configuration that is complete and consistent. Only [`check`] makes one.
///
/// Every id in it is of its kind, every reference in it leads to a point or the device of it, every input of
/// the rule has one point that fits, and every point of the allow list can be written. Nothing in it changes
/// while the node runs. Its debug form has no name and no reason that a person has written.
pub struct Configuration {
    file: Digest,
    zone_of_the_check: TimeZone,
    zones: SystemZones,
    site: Site,
    beside_the_rows: BesideTheRows,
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

    /// What the file says of the site, which is what its [rows](rows_of) say. A part of the node does not take its settings
    /// here.
    #[must_use]
    pub const fn site(&self) -> &Site {
        &self.site
    }

    /// What only the file says and [`from_rows`] needs.
    #[must_use]
    pub const fn beside_the_rows(&self) -> &BesideTheRows {
        &self.beside_the_rows
    }

    /// The time zone that the file names, and `Etc/UTC` when it names none, with the zone data that the check has chosen.
    ///
    /// Only what makes the one site that the node runs by asks here. The parts of the node ask that.
    #[must_use]
    pub const fn zone_of_the_check(&self) -> &TimeZone {
        &self.zone_of_the_check
    }

    /// The zone files of the operating system that the check was given. Whoever needs another zone than that of the file
    /// looks for it in the same ones.
    #[must_use]
    pub const fn zones(&self) -> &SystemZones {
        &self.zones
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

impl fmt::Debug for Configuration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Each field stands here, so whoever adds one decides whether it can be shown.
        let Self {
            file,
            zone_of_the_check,
            zones: _,
            site,
            beside_the_rows,
            level_table,
            allow_list,
            store,
            api,
            defaults,
        } = self;
        f.debug_struct("Configuration")
            .field("file", file)
            .field("zone_of_the_check", zone_of_the_check.name())
            .field("site", site)
            .field("beside_the_rows", beside_the_rows)
            // It keeps the name of whoever confirmed it to itself.
            .field("level_table", level_table)
            .field("allow_list", allow_list)
            .field("store", store)
            .field("api", api)
            .field("defaults", defaults)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
impl Configuration {
    /// The same with a first point that no row says. No file gives that.
    pub(crate) fn with_a_point_without_a_row(mut self) -> Self {
        self.site.points[0].point.stale_after += std::time::Duration::from_millis(1);
        self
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
    let whole = Place {
        line: 1,
        key: String::new(),
    };
    answer(findings, accepted, At::File(whole))
}

/// The answer of a check: what it `accepted`, when it found nothing.
fn answer<T>(findings: Findings, accepted: Option<T>, whole: At) -> Result<T, Refused> {
    match (findings.into_refused(), accepted) {
        (None, Some(accepted)) => Ok(accepted),
        (Some(refused), _) => Err(refused),
        // Something was refused and nobody said so. It is not taken all the same.
        (None, None) => Err(Refused {
            findings: vec![Finding {
                place: whole,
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

    // A zone that is a default is no part of what the file says: it must not take away the one that a site has.
    let named = file.time_zone.as_ref().filter(|it| it.is_named);
    let named = named.map(|it| it.zone.name().clone());
    let site = site::checked(&file.things, named, findings);

    let beside_the_rows = BesideTheRows::of(&file.things)?;
    let allow_list = beside_the_rows.allow_list.iter().map(|it| it.value);
    Some(Configuration {
        file: digest,
        zone_of_the_check: file.time_zone?.zone,
        zones: zones.clone(),
        site: site?,
        level_table: file.level_table?,
        allow_list: allow_list.collect(),
        beside_the_rows,
        store: file.store?,
        api: file.api?,
        defaults: context.defaults.into_inner(),
    })
}
