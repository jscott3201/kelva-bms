//! Which copy of the zone data the node uses, and why.

use std::cmp::Ordering;
use std::error::Error;
use std::fmt;

use jiff::tz::TimeZone as Rules;

use super::TimeZone;
use super::name::ZoneName;
use super::system::SystemZones;

/// The name of a release of the IANA time zone database, such as `2026f`. A later release is greater.
///
/// The letters go from `a` to `z`, then from `za` to `zz`, so the order of the names as text is that of the releases.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Release(Box<str>);

impl Release {
    /// The release that `said` begins with: four digits, and one or two lower-case letters. What follows them is of no
    /// account, such as `-rearguard`.
    pub(super) fn at_start_of(said: &[u8]) -> Option<Self> {
        let digits = said.iter().take_while(|byte| byte.is_ascii_digit()).count();
        let behind = said.iter().skip(digits);
        let letters = behind.take_while(|byte| byte.is_ascii_lowercase()).count();
        let is_release = digits == 4 && (1..=2).contains(&letters);
        let name = said.iter().take(digits + letters);
        is_release.then(|| Self(name.copied().map(char::from).collect()))
    }

    /// The release of the bundled copy.
    fn bundled() -> Self {
        Self(jiff_tzdb::VERSION.into())
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Release {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The two copies of the zone data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The zone files of the operating system.
    System,
    /// The copy that is a part of this build of the node.
    Bundled,
}

impl Source {
    /// Its one spelling in the store, the API and the exports.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Bundled => "bundled",
        }
    }
}

/// Why the node uses the copy that it uses. Only with the first one is it the operating system's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// The operating system's copy is of a later release, and has the zone.
    SystemIsNewer,
    /// Both are of the same release. The bundled copy is the one that was tested.
    SameRelease,
    /// The operating system's copy is of an earlier release.
    SystemIsOlder,
    /// The operating system's copy does not say its release, so it counts as older.
    NoReleaseDeclared,
    /// The operating system has no zone files, as in many container images.
    NoSystemFiles,
    /// The operating system's copy is newer and has no file for the zone, spelled so. Its list of names does not count:
    /// Debian and Ubuntu have the old names in a package of their own, and list them without it too.
    FileMissing,
    /// The operating system's copy is newer, and its file for the zone is longer than any such file.
    FileTooLarge,
    /// The operating system's copy is newer, and its file for the zone is no zone file.
    FileDoesNotParse,
    /// The operating system does not give the zone's file or its release, something else stands in the place of one of
    /// them, or the release was another one each time that it was read.
    Unreadable,
}

impl Reason {
    /// Its one spelling in the store, the API and the exports.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::SystemIsNewer => "system_is_newer",
            Self::SameRelease => "same_release",
            Self::SystemIsOlder => "system_is_older",
            Self::NoReleaseDeclared => "no_release_declared",
            Self::NoSystemFiles => "no_system_files",
            Self::FileMissing => "file_missing",
            Self::FileTooLarge => "file_too_large",
            Self::FileDoesNotParse => "file_does_not_parse",
            Self::Unreadable => "unreadable",
        }
    }
}

/// The zone data in use: one of the two copies, for every zone that anybody on the node asks for.
#[derive(Clone, Debug)]
pub struct ZoneData {
    /// The operating system's copy when it is the one in use.
    system: Option<SystemZones>,
    release: Release,
    reason: Reason,
}

impl ZoneData {
    /// Which copy it is.
    #[must_use]
    pub const fn source(&self) -> Source {
        match self.system {
            Some(_) => Source::System,
            None => Source::Bundled,
        }
    }

    /// Its release.
    #[must_use]
    pub const fn release(&self) -> &Release {
        &self.release
    }

    /// Why it is this copy.
    #[must_use]
    pub const fn reason(&self) -> Reason {
        self.reason
    }

    /// Another zone from the same copy, and never from the other one.
    ///
    /// When the operating system's copy is in use this reads its files. After an update of the operating system it finds
    /// none until the node starts again, because the files are then of another release than the one in use.
    ///
    /// # Errors
    ///
    /// [`NoSuchZone`] when this copy does not have it.
    pub fn zone(&self, name: &ZoneName) -> Result<TimeZone, NoSuchZone> {
        let rules = match &self.system {
            None => bundled_rules(name).ok_or(self.reason),
            Some(system) => {
                let same_release = || match system.release()? {
                    release if release == self.release => Ok(()),
                    _ => Err(Reason::Unreadable),
                };
                settled(same_release, || system.rules(name)).map(|((), rules)| rules)
            }
        };
        let (name, data) = (name.clone(), self.clone());
        match rules {
            Ok(rules) => Ok(TimeZone { name, data, rules }),
            Err(reason) => Err(NoSuchZone { name, data, reason }),
        }
    }
}

/// Chooses the zone data for a site in the zone `name`, and gives the zone from it.
///
/// It is the operating system's copy when that one is of a later release than the bundled one and has a file for this
/// zone that can be used. In every other case it is the bundled copy, for every zone: [`Reason`] has the cases. A copy
/// that cannot be used never makes a site's zone UTC.
///
/// This reads files, so the node calls it when it starts and keeps the answer. It writes nothing.
///
/// # Errors
///
/// [`NoSuchZone`] when the copy that is chosen does not have the zone, spelled so. An older copy may have it.
pub fn choose(name: &ZoneName, system: &SystemZones) -> Result<TimeZone, NoSuchZone> {
    let bundled = Release::bundled();
    let later_release = || {
        let release = system.release()?;
        match release.cmp(&bundled) {
            Ordering::Greater => Ok(release),
            Ordering::Equal => Err(Reason::SameRelease),
            Ordering::Less => Err(Reason::SystemIsOlder),
        }
    };
    match settled(later_release, || system.rules(name)) {
        Ok((release, rules)) => Ok(TimeZone {
            name: name.clone(),
            data: ZoneData {
                system: Some(system.clone()),
                release,
                reason: Reason::SystemIsNewer,
            },
            rules,
        }),
        Err(reason) => {
            let data = ZoneData {
                system: None,
                release: bundled,
                reason,
            };
            data.zone(name)
        }
    }
}

/// Chooses the zone data for a site that names no zone. Its zone is `Etc/UTC`.
#[must_use]
pub fn choose_utc(system: &SystemZones) -> TimeZone {
    // The bundled copy has this zone, so the other way is not taken. It would be right too: UTC has no rules to look up.
    choose(&ZoneName::utc(), system).unwrap_or_else(|missing| TimeZone {
        name: missing.name,
        data: missing.data,
        rules: Rules::UTC,
    })
}

/// Reads the release, then the rules, and then the release once more: an update of the operating system can run
/// meanwhile, and rules of one release would go by the name of another. When it did, this begins again, once.
///
/// An update that has put the zone's file there and not yet the one that says the release is not seen. The rules are
/// then the later ones already, and the next start says so.
pub(super) fn settled<T: PartialEq, R>(
    mut release: impl FnMut() -> Result<T, Reason>,
    mut rules: impl FnMut() -> Result<R, Reason>,
) -> Result<(T, R), Reason> {
    for _ in 0..2 {
        let before = release()?;
        let found = rules();
        if release().as_ref() == Ok(&before) {
            return Ok((before, found?));
        }
    }
    Err(Reason::Unreadable)
}

/// The rules of the zone in the bundled copy, when it has one that is spelled so.
fn bundled_rules(name: &ZoneName) -> Option<Rules> {
    // This finds a name in any capitals, and says how the copy spells it.
    let (spelled, file) = jiff_tzdb::get(name.as_str())?;
    if spelled != name.as_str() {
        return None;
    }
    Rules::tzif(spelled, file).ok()
}

/// The zone data in use does not have the zone that was asked for.
#[derive(Clone, Debug)]
pub struct NoSuchZone {
    name: ZoneName,
    data: ZoneData,
    reason: Reason,
}

impl NoSuchZone {
    /// The name that was asked for.
    #[must_use]
    pub const fn name(&self) -> &ZoneName {
        &self.name
    }

    /// The data that does not have it.
    #[must_use]
    pub const fn data(&self) -> &ZoneData {
        &self.data
    }

    /// When the operating system's copy is in use, what is wrong with its file for this zone. When the bundled one is,
    /// why that is so.
    #[must_use]
    pub const fn reason(&self) -> Reason {
        self.reason
    }
}

impl fmt::Display for NoSuchZone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let copy = match self.data.source() {
            Source::System => "of the operating system",
            Source::Bundled => "bundled with the node",
        };
        let Self { name, data, .. } = self;
        write!(
            f,
            "the zone data in use, release {} {copy}, gives no time zone {name}: a name is spelled exactly as there, \
             capitals too",
            data.release
        )
    }
}

impl Error for NoSuchZone {}
