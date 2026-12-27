//! What a start would publish of the node file: the rows that the head is to have.
//!
//! [`Wanted::of`] works it out before anything is written, from the file that was checked and the rows that were read of
//! the head. It reads no store and no clock, and of the machine only the zone data, when the site has another time zone
//! than the file names. So a start knows every refusal that comes of the rows before it is counted.
//!
//! # Whose a row is
//!
//! - **The network, the device, the points and the rule with its inputs** are those of the file, for as long as the file
//!   has their tables. One that only the head has goes away, whoever made it, and one that is wrong there is replaced: the
//!   file is the only way to set them.
//! - **The time zone** is that of the file while the site has none, or while the one that it has came from the file.
//! - **Every other row** stays as it is. The file does not have its table, and that does not say that it is to go.
//!
//! # What is refused
//!
//! - A row of a record or of a setting that this build does not know, in whatever section it stands and also when nothing
//!   differs. Nobody could say what it means, and so not that the node runs what is published.
//! - What the plan of the difference would refuse because of any row of the site: that plan comes only after the start is
//!   counted. One thing is left for it, that the head would be [too large](kelva_model::load::HEAVIEST_HEAD) then.
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md` (AIO-17), "The node settings
//! file is kept small" and "The rows that the node file fills".

use std::error::Error;
use std::fmt;

use kelva_base::time_zone::{TimeZone, ZoneName, choose};
use kelva_model::check;
use kelva_model::record::{
    DEVICE, FAULT_RULE, NETWORK, POINT, RECORDS, RULE_INPUT, Record, SETTING,
};
use kelva_model::revision::{ChangedBy, LastChange};
use kelva_model::rows::{Difference, Fields, HeadRows, NoDifference, RowId, SiteRows};
use kelva_model::section::Section;
use kelva_runtime::author::Author;

use super::finding::{At, Findings, Problem, Refused, counted};
use super::rows::{NoRow, TIME_ZONE, from_rows, rows_of};
use super::{Configuration, Site};

/// The records of which the file has the whole table.
const OF_THE_FILE: [Record; 5] = [NETWORK, DEVICE, POINT, FAULT_RULE, RULE_INPUT];

/// The sections that say what the node runs. The others can be wrong without that being so.
const RUN: [Section; 3] = [Section::Drivers, Section::Control, Section::Settings];

/// What the head is to be, so that it says what the node file does. Its debug form does not show what a row says.
pub struct Wanted {
    /// Every row that the head is to have.
    pub rows: SiteRows,
    /// The site that these rows make. **Nothing runs by it before the head has these rows,** which
    /// [`SaidByTheHead`](crate::head::SaidByTheHead) sees to. It has this file as the one that approved each input that
    /// passes a fault, and that was whoever changed the row last.
    pub site: Site,
    /// The time zone that this site has, or UTC while it has none, with its zone data.
    pub zone: TimeZone,
    /// What has to change in the head. It has no row when the head says all of it already.
    pub difference: Difference,
    /// The two time zones, when the file names another one than the site keeps.
    pub ignored_zone: Option<IgnoredZone>,
}

/// Without what the rows and the site say, because this goes into the log: a name and a reason can name a person.
impl fmt::Debug for Wanted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Wanted")
            .field("rows", &self.rows.len())
            .field("zone", self.zone.name())
            .field("changes", &self.difference.rows().len())
            .field("ignored_zone", &self.ignored_zone)
            .finish_non_exhaustive()
    }
}

/// A time zone of the file that is not published, because somebody else has set that of the site, or nobody can say who
/// has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IgnoredZone {
    /// The one that the file names.
    pub of_the_file: ZoneName,
    /// The one that the site has and keeps.
    pub of_the_site: ZoneName,
}

impl Wanted {
    /// What `file` makes of this head.
    ///
    /// `head` has the rows of [every section](Section::ALL). `zone_changed` is the last change of its
    /// [row with the time zone](time_zone_row), and with `None` nobody can say who has made it. Both are of the same head.
    /// When a section was not read, that is noticed only if the file has a row for it.
    ///
    /// # Errors
    ///
    /// [`NotWanted`], with everything that is in the way.
    pub fn of(
        file: &Configuration,
        head: HeadRows,
        zone_changed: Option<LastChange>,
    ) -> Result<Self, NotWanted> {
        let is_kept =
            |row: &RowId, _: &Fields| !OF_THE_FILE.iter().any(|it| it.name() == row.record);
        let mut rows = those(head.rows(), is_kept);
        let zone = WhichZone::of(file.site().time_zone(), &rows, zone_changed);
        let difference = match rows_of(file.site()) {
            Ok(mut of_the_file) => {
                if zone.stays {
                    of_the_file.remove(&time_zone_row());
                }
                rows.append(&mut of_the_file);
                let difference = Difference::of(head, &rows);
                difference.map_err(|why| NoChange::Difference(Box::new(why)))
            }
            Err(no_row) => Err(NoChange::Row(no_row)),
        };

        let runs = |section| RUN.contains(&section);
        let is_whole = !matches!(difference, Err(NoChange::Row(_)));
        let is_same = matches!(&difference, Ok(it) if it.rows().is_empty());
        // A plan looks at every row that there is then. Otherwise the known rows of what does not run are put aside.
        let is_planned = is_whole && !is_same;
        let stays_aside = |row: &RowId, _: &mut _| section_of(row).is_some_and(|it| !runs(it));
        let mut aside: SiteRows = match is_planned {
            true => SiteRows::new(),
            false => rows.extract_if(.., stays_aside).collect(),
        };
        let wrong = check::of_rows(&rows);
        rows.append(&mut aside);
        let findings = Findings::new();
        for it in wrong.first() {
            findings.add(At::Row(it.place.clone()), Problem::NotARow(it.problem));
        }
        findings.left_out(wrong.more());
        // Whatever else is wrong with one.
        let is_unknown = |row: &&RowId| row.record == SETTING.name() && row.key != TIME_ZONE;
        for row in rows.keys().filter(is_unknown) {
            let (row, field) = (row.clone(), None);
            findings.add(At::Row(check::Place { row, field }), Problem::NoSuchSetting);
        }

        // Without the settings: those are told above, and because of one nobody would look at the others. A time zone that
        // is right comes along.
        let of_what_runs = those(&rows, |row, fields| match section_of(row) {
            Some(Section::Settings) => {
                let alone = || SiteRows::from([(row.clone(), fields.clone())]);
                *row == time_zone_row() && check::of_rows(&alone()).is_empty()
            }
            section => section.is_some_and(runs),
        });
        let approved_by = |_: &RowId| Author::NodeFile(file.file());
        let site = from_rows(&of_what_runs, file.beside_the_rows(), approved_by);
        let site = site.map_err(|refused| {
            for it in refused.findings {
                // Without the rows of the file all of its tables are missing, and that is nothing to tell.
                if is_whole || matches!(it.place, At::Row(_)) {
                    findings.add(it.place, it.problem);
                }
            }
            findings.left_out(refused.more);
        });
        let with_data = zone.with_data(file, &findings);
        match (site, with_data, difference, findings.into_refused()) {
            (Ok(site), Some(with_data), Ok(difference), None) => Ok(Self {
                rows,
                site,
                zone: with_data,
                difference,
                ignored_zone: zone.ignored,
            }),
            (_, _, difference, rows) => Err(NotWanted {
                rows,
                change: difference.err(),
            }),
        }
    }
}

/// The row that has the time zone of the site.
#[must_use]
pub fn time_zone_row() -> RowId {
    let [record, key] = [SETTING.name(), TIME_ZONE].map(str::to_owned);
    RowId { record, key }
}

/// The section of the record of this row. `None` for a record that nobody has declared.
fn section_of(row: &RowId) -> Option<Section> {
    let record = RECORDS.iter().find(|it| it.name() == row.record);
    record.map(Record::section)
}

fn those(rows: &SiteRows, are: impl Fn(&RowId, &Fields) -> bool) -> SiteRows {
    let rows = rows.iter().filter(|(row, fields)| are(row, fields));
    rows.map(|(row, fields)| (row.clone(), fields.clone()))
        .collect()
}

/// Which time zone the site is to have.
struct WhichZone {
    /// Whether the row of the head stays.
    stays: bool,
    /// `None` when the site has none, or one in the head that is no name.
    name: Option<ZoneName>,
    ignored: Option<IgnoredZone>,
}

impl WhichZone {
    /// That of the head when somebody else than the file has set it or nobody can say who has, otherwise that of the file,
    /// and otherwise that of the head.
    fn of(of_the_file: Option<&ZoneName>, head: &SiteRows, changed: Option<LastChange>) -> Self {
        let row = head.get(&time_zone_row());
        let of_the_site = row.and_then(|it| it.get("value")?.as_str());
        let of_the_site = of_the_site.and_then(|it| ZoneName::new(it).ok());
        let is_the_files = changed.is_some_and(|it| matches!(it.by, ChangedBy::NodeFile(_)));
        let stays = row.is_some() && !(is_the_files && of_the_file.is_some());
        if !stays {
            return Self {
                stays,
                name: of_the_file.cloned(),
                ignored: None,
            };
        }
        let both = of_the_file.zip(of_the_site.as_ref());
        let both = both.filter(|(file, site)| file != site);
        Self {
            stays,
            ignored: both.map(|(file, site)| IgnoredZone {
                of_the_file: file.clone(),
                of_the_site: site.clone(),
            }),
            name: of_the_site,
        }
    }

    /// The zone, or `None` and a finding when the zone data does not have it.
    fn with_data(&self, file: &Configuration, findings: &Findings) -> Option<TimeZone> {
        let of_the_check = file.zone_of_the_check();
        let name = self.name.as_ref();
        // The check has chosen the data for that of the file, and for UTC when it names none.
        let Some(name) = name.filter(|it| *it != of_the_check.name()) else {
            return Some(of_the_check.clone());
        };
        let zone = choose(name, file.zones());
        let zone = zone.map_err(|error| {
            let (row, field) = (time_zone_row(), Some("value".to_owned()));
            let place = At::Row(check::Place { row, field });
            findings.add(place, Problem::NoSuchZone(Box::new(error)));
        });
        zone.ok()
    }
}

/// Why nothing of a node file is published on this head, and no node starts with the two. At least one of them is there.
#[derive(Debug)]
pub struct NotWanted {
    /// Everything that is wrong with a row of the site as it would be, by the name of the row.
    pub rows: Option<Refused>,
    /// Why there is no difference.
    pub change: Option<NoChange>,
}

/// Why nobody can say what a file changes in the head, or no draft can hold it.
#[derive(Debug)]
pub enum NoChange {
    /// Something of the file has no row. No file that was checked comes to this.
    Row(NoRow),
    /// The rows of the head do not become the wanted ones.
    Difference(Box<NoDifference>),
}

impl fmt::Display for NoChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Row(no_row) => no_row.fmt(f),
            Self::Difference(refused) => refused.fmt(f),
        }
    }
}

impl fmt::Display for NotWanted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let change = self.change.iter().map(|it| it as &dyn fmt::Display);
        let rows = self.rows.iter().flat_map(|it| &it.findings);
        let rows = rows.map(|it| it as &dyn fmt::Display);
        counted(
            f,
            change.chain(rows),
            self.rows.as_ref().map_or(0, |it| it.more),
        )
    }
}

impl Error for NoChange {}
impl Error for NotWanted {}
