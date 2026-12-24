//! The time zone of the site, and which zone data the node uses for it.
//!
//! The [check of the node file](crate::configuration) has chosen the zone data, and nothing chooses again: an upgrade of
//! the operating system in between would give the zone by the rules of one release under the name of another.
//!
//! `node.zone_data.changed` is in the journal at the first start of a store, and at each start with other zone data than the
//! newest entry of the kind has. That can move the times of a schedule. Another zone with the same data has no entry, and
//! neither has another reason for it. The entry is stored in the change that [counts the start](super::journal::Journal::start),
//! so no start has a number and zone data that nobody recorded.
//!
//! An entry that cannot be read says nothing of what was in use, so the start writes a new one. The next start goes by that,
//! with one exception: a damaged index can have a number for the old entry that is higher than any in the journal. Then each
//! start writes one more with `previous_unreadable`, until the numbers of the journal have passed it.
//!
//! The design is the units, locale and time note, `docs/design/units-locale-time.md` (AIO-1038), "Zone rules".

use kelva_base::journal::{Body, NoEntry, last_of_kind};
use kelva_base::store::Writer;
use kelva_base::time_zone::{Reason, Source, TimeZone, ZoneData};
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use crate::configuration::Configuration;

/// The longest name of a release that is taken from the journal, in bytes. Those of today have five or six.
const LONGEST_RELEASE: usize = 16;

/// The time zone of the site, with the zone data that every other zone comes from too. Whoever needs either asks here, and
/// nobody reads the key of the node file.
///
/// It is the zone of the node file, and UTC when that names none. It is never that of the operating system. From AIO-1029 on
/// it is the zone of the site's head revision, and no start puts that of the file over one that a person has set.
pub(super) const fn of_the_site(configuration: &Configuration) -> &TimeZone {
    configuration.time_zone()
}

/// Says in the log which time zone the site has, and which zone data the node uses. When a file of the operating system is
/// why it is not that copy, a person can put that right.
pub(super) fn tell(zone: &TimeZone) {
    let data = zone.data();
    let (zone, source, release) = (zone.name(), data.source().code(), data.release());
    let reason = data.reason().code();
    match data.reason() {
        Reason::FileMissing
        | Reason::FileTooLarge
        | Reason::FileDoesNotParse
        | Reason::Unreadable => warn!(
            %zone, source, %release, reason,
            "the site has its time zone, and the zone data of the operating system cannot be used for it"
        ),
        Reason::SystemIsNewer
        | Reason::SameRelease
        | Reason::SystemIsOlder
        | Reason::NoReleaseDeclared
        | Reason::NoSystemFiles => {
            info!(%zone, source, %release, reason, "the site has its time zone");
        }
    }
}

/// The node uses other zone data than the entry of this kind before this one has, there is none before it, or that one cannot
/// be read. In the last case the data can be the same as before. With other data, local times can be other ones from here on,
/// and with them those of a schedule.
//
// Every field has a bound, and there is no list, so it always fits.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(super) struct ZoneDataChanged {
    /// The time zone of the site, by its name in the IANA database. Another one alone makes no entry.
    zone: String,
    /// Which copy of the zone data the node uses, for every zone: that of the operating system, or the one that is bundled
    /// with the node.
    #[cfg_attr(test, schemars(extend("enum" = tests::sources())))]
    source: String,
    /// The IANA release of that copy.
    release: String,
    /// Why it is this copy. A file that is missing, too large or does not parse is that of the site's zone.
    #[cfg_attr(test, schemars(extend("enum" = tests::reasons())))]
    reason: &'static str,
    /// What the entry of this kind before this one has. It is null when there is none, and when it cannot be read.
    before: Option<InUse>,
    /// Whether there is an entry of this kind before this one, and it cannot be read.
    previous_unreadable: bool,
}

/// The zone data that was in use.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct InUse {
    /// Which copy it was.
    #[cfg_attr(test, schemars(extend("enum" = tests::sources())))]
    source: String,
    /// Its IANA release.
    release: String,
}

impl InUse {
    fn of(data: &ZoneData) -> Self {
        Self {
            source: data.source().code().to_owned(),
            release: data.release().to_string(),
        }
    }

    /// Whether this build knows what it says. The release may be one that it has never heard of.
    fn is_known(&self) -> bool {
        let is_source = |source: Source| source.code() == self.source;
        let release = self.release.as_bytes();
        [Source::System, Source::Bundled].into_iter().any(is_source)
            && (1..=LONGEST_RELEASE).contains(&release.len())
            && release.iter().all(u8::is_ascii_alphanumeric)
    }
}

impl ZoneDataChanged {
    /// The entry of a start that uses the data of `zone`, unless the newest one in the store of `writer` has the same. It
    /// belongs into the change that counts the start. The log has why the newest one cannot be read.
    ///
    /// It reads in a transaction of its own. A change that has met a damaged page takes nothing any more.
    pub(super) fn since_the_newest(zone: &TimeZone, writer: &mut Writer) -> Option<Self> {
        let now = InUse::of(zone.data());
        let (before, previous_unreadable) = match newest(writer) {
            Ok(before) => (before, false),
            Err(error) => {
                error!(%error, "the journal cannot say which zone data the node used before");
                (None, true)
            }
        };
        (before.as_ref() != Some(&now)).then(|| Self {
            zone: zone.name().to_string(),
            source: now.source,
            release: now.release,
            reason: zone.data().reason().code(),
            before,
            previous_unreadable,
        })
    }
}

/// What the newest entry has, however many entries of other kinds are behind it. `None` when there is none. The error says
/// why it cannot be read.
fn newest(writer: &mut Writer) -> Result<Option<InUse>, String> {
    let kind = ZoneDataChanged::KIND.name();
    let entry = writer.read(|moment| last_of_kind(moment, kind, u64::MAX));
    let Some(entry) = entry.map_err(|error: NoEntry| error.to_string())? else {
        return Ok(None);
    };
    // It has more fields than these.
    let in_use = serde_json::from_str(&entry.body).ok();
    let in_use = in_use.filter(InUse::is_known);
    let not_understood = || format!("this build cannot read the entry {}", entry.sequence);
    in_use.ok_or_else(not_understood).map(Some)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use kelva_base::clock::Clock;
    use kelva_base::journal::SHAPE;
    use kelva_base::store::Store;
    use kelva_base::time_zone::choose_utc;

    use super::*;
    use crate::node::journal::Journal;
    use crate::node::tests::building::{Folder, Log, boot, untrusted};
    use crate::node::tests::made_up_zones::none;

    // The words of the fields that have a few only, for the schema.
    pub(super) fn sources() -> impl Serialize {
        [Source::System, Source::Bundled].map(Source::code)
    }

    /// One that is not in the list does not compile.
    pub(super) fn reasons() -> impl Serialize {
        macro_rules! every_reason {
            ($($reason:ident)+) => {{
                let _ = |reason| match reason {
                    $(Reason::$reason => (),)+
                };
                [$(Reason::$reason.code()),+]
            }};
        }
        every_reason! {
            SystemIsNewer SameRelease SystemIsOlder NoReleaseDeclared NoSystemFiles
            FileMissing FileTooLarge FileDoesNotParse Unreadable
        }
    }

    /// The start after an entry goes by its words, or has a line in the log. The next entry repeats them, and has to fit into
    /// the journal.
    #[test]
    fn an_entry_of_another_build_counts_only_when_this_one_knows_its_words() {
        let folder = Folder::new();
        let store = Store::open(&folder.store()).unwrap();
        let zone = choose_utc(&none());
        let goes_by = |source: &str, release: &str| {
            let entry = || {
                let mut writer = store.writer(&[SHAPE]).unwrap();
                ZoneDataChanged::since_the_newest(&zone, &mut writer).unwrap()
            };
            let mut other = entry();
            (other.source, other.release) = (source.to_owned(), release.to_owned());
            let clock = Clock::system();
            Journal::start(&store, clock, untrusted(), boot("first"), Some(other)).unwrap();
            let log = Log::new();
            let next = entry();
            let lines = log.with("");
            let words = "ERROR the journal cannot say which zone data the node used before error=this build cannot read the entry ";
            assert!(
                lines.iter().all(|line| line.starts_with(words)),
                "{lines:?}"
            );
            assert_eq!(lines.len(), usize::from(next.previous_unreadable));
            let before = next.before.map(|it| (it.source, it.release));
            assert_eq!(before.is_none(), next.previous_unreadable);
            assert!(before.is_none_or(|it| it == (source.to_owned(), release.to_owned())));
            !next.previous_unreadable
        };
        for source in ["system", "bundled"] {
            for release in ["1996a", "2031zz", "2040rc1", "a234567890123456"] {
                assert!(goes_by(source, release), "{source} {release}");
            }
            for release in ["", "1996 a", "1996a\n", "1996\u{e9}", "a2345678901234567"] {
                assert!(!goes_by(source, release), "{source} {release}");
            }
        }
        // An update of the node can bundle the very release that it took from the operating system until then.
        assert!(goes_by("system", zone.data().release().as_str()));
        for source in ["", "System", "site", "file_missing"] {
            assert!(!goes_by(source, "1996a"), "{source}");
        }
    }
}
