//! What the node file alone says of who may command what: the allow list, the level table, and how many commands the API
//! takes in a minute.
//!
//! No site revision has them, because nobody can sign in yet to change them. The file says them at each start, and a change of
//! one publishes nothing. So `node.file_authority.changed` in the journal is the only record of it, and nobody could add one
//! later. That is why nothing gets them before the entry is stored: [`Unrecorded::record`] is the one way to them, and a store
//! that does not take the entry refuses the start.
//!
//! There is an entry at the first start of a store, and at each start with another list, table or number than the newest entry
//! of the kind has. What the file says is compared, and not how it says it: a comment, another order of the points and a
//! default that is written out are no change. The start has published the site of the file by then, so no entry tells of a file
//! that was refused. A start that ends between the two leaves the entry to the next one.
//!
//! An entry that cannot be read says nothing of what was in force, so the start writes a new one, as for the
//! [zone data](super::zone_data), with the one exception that is told there. When it is the store that gives no answer, such as
//! one that another program keeps busy, nobody knows whether anything is wrong with the entry, and the start is refused.
//! Nothing here notices that somebody has taken the newest entry out: the start goes by the one before it. The check of the
//! whole journal finds that (AIO-1117).
//!
//! Who confirmed the level table is somebody's name. It is in the [digest](of_the_table) of the table, so that another person is
//! a change, and nowhere else: not in the entry, in an error or in the log.
//!
//! The design is the configuration note, `docs/design/configuration-identity.md` (AIO-17), "The node settings file is kept
//! small".

use std::error::Error;
use std::fmt;
use std::num::NonZeroU32;
use std::time::UNIX_EPOCH;

use kelva_base::digest::Digest;
use kelva_base::id::{PointId, ServiceId};
use kelva_base::journal::{
    Body, NoEntry, NotAnEntry, NotAppended, SHAPE, SUBJECT_SHAPE, Stamps, StoredEntry, append,
    last_of_kind,
};
use kelva_base::store::{ChangeError, Store, StoreError, Writer};
use kelva_points::command::{Level, LevelTable};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use tracing::error;

use super::journal::entry;
use crate::configuration::Configuration;
use crate::head::{of_the_journal, of_the_store};

/// The three, for the parts that go by them.
#[derive(Debug)]
pub(super) struct FileAuthority {
    /// Which slot each level has, and who confirmed that.
    pub(super) level_table: LevelTable,
    /// The points that may be commanded.
    pub(super) allow_list: Vec<PointId>,
    /// How many commands the API takes in a minute.
    pub(super) commands_per_minute: NonZeroU32,
}

/// The three of a node file, of which the journal does not know yet. **Nothing may go by them.**
pub(super) struct Unrecorded {
    node_file: Digest,
    says: FileAuthority,
}

/// The node file says something else of the allow list, the level table or the commands per minute than the entry of this kind
/// before this one, there is none before it, or that one cannot be read. In the last case nothing need have changed.
//
// Four digests, two numbers and a word: it always fits.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(super) struct FileAuthorityChanged {
    /// The digest of the node file, byte for byte.
    node_file: String,
    /// What the node goes by from this start on.
    now: InForce,
    /// What the entry of this kind before this one has. It is null when there is none, and when it cannot be read.
    before: Option<InForce>,
    /// Whether there is an entry of this kind before this one, and it cannot be read.
    previous_unreadable: bool,
}

/// What decides who may command what. Each digest is the SHA-256 of what the file says, whatever the order or the comments are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct InForce {
    /// The digest of the points that may be commanded.
    allow_list: String,
    /// The digest of the priority of each level, and of who confirmed the table and when, if somebody has.
    level_table: String,
    /// How many commands the API takes in a minute, from all callers together. It is the default when the file names none.
    commands_per_minute: NonZeroU32,
}

/// Why the start could not record the three. Nothing goes by them then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotJournaled {
    /// The store cannot be opened for it, or gives no answer.
    Store(StoreError),
    /// What there is to say makes no entry.
    NoEntry(NotAnEntry),
    /// The entry is not stored, or nobody knows whether it is.
    Change(ChangeError<NotAppended>),
}

impl Unrecorded {
    /// Those of this file.
    pub(super) fn of(file: &Configuration) -> Self {
        Self {
            node_file: file.file(),
            says: FileAuthority {
                level_table: file.level_table().clone(),
                allow_list: file.allow_list().to_vec(),
                commands_per_minute: file.commands_per_minute(),
            },
        }
    }

    /// Gives them once `store` has an entry that says the same. That is the newest one, or one that this stores for `by`, the
    /// node.
    ///
    /// It blocks, and waits three times at most for a store that is busy.
    ///
    /// # Errors
    ///
    /// [`NotJournaled`]. The next start goes by what is stored then, so it adds no second entry.
    pub(super) fn record(
        self,
        store: &Store,
        by: ServiceId,
        stamps: &Stamps,
    ) -> Result<FileAuthority, NotJournaled> {
        let mut writer = store.writer(&[SHAPE, SUBJECT_SHAPE])?;
        let now = InForce::of(&self.says);
        // In a transaction of its own: a change that has met a damaged page takes nothing any more.
        let (before, previous_unreadable) = match Newest::read(&mut writer)? {
            Newest::Nothing => (None, false),
            Newest::This(before) => (Some(before), false),
            Newest::Unreadable(error) => {
                error!(
                    %error,
                    "the journal cannot say which allow list, level table and commands per minute the node went by before"
                );
                (None, true)
            }
        };
        if before.as_ref() == Some(&now) {
            return Ok(self.says);
        }
        let changed = FileAuthorityChanged {
            node_file: self.node_file.to_string(),
            now,
            before,
            previous_unreadable,
        };
        let entry = entry(stamps.now(), by, changed).map_err(NotJournaled::NoEntry)?;
        let stored = writer.change(|change| append(change, &entry));
        stored.map_err(NotJournaled::Change)?;
        Ok(self.says)
    }
}

impl InForce {
    fn of(says: &FileAuthority) -> Self {
        Self {
            allow_list: of_the_list(&says.allow_list).to_string(),
            level_table: of_the_table(&says.level_table).to_string(),
            commands_per_minute: says.commands_per_minute,
        }
    }

    /// What this body of an entry has. `None` when this build cannot read it. The entry can be of another build, in which a
    /// digest covers more, or in which the file may name a higher number.
    fn read(body: &str) -> Option<Self> {
        // It has more fields than this one.
        #[derive(Deserialize)]
        struct Entry {
            now: InForce,
        }
        let Entry { now } = serde_json::from_str(body).ok()?;
        let digests = [&now.allow_list, &now.level_table];
        let are_digests = digests.iter().all(|it| it.parse::<Digest>().is_ok());
        are_digests.then_some(now)
    }
}

/// What the newest entry of the kind has.
#[derive(Debug)]
enum Newest {
    /// There is none.
    Nothing,
    This(InForce),
    /// There is one, or there may be, and it cannot be read for this reason.
    Unreadable(String),
}

impl Newest {
    /// Looks for it in the store of `writer`, however many entries of other kinds are behind it.
    fn read(writer: &mut Writer) -> Result<Self, StoreError> {
        let kind = FileAuthorityChanged::KIND.name();
        Self::of(writer.read(|moment| last_of_kind(moment, kind, u64::MAX)))
    }

    /// An error of the store stays one, unless it may be about what was read: SQLite tells of a damaged page in words only, and
    /// so does the journal of a wrong index. When only that page is lost, the store takes the new entry, and the next start goes
    /// by it. When the disk takes nothing, the entry is not stored, and that refuses the start.
    fn of(found: Result<Option<StoredEntry>, NoEntry>) -> Result<Self, StoreError> {
        match found {
            Ok(None) => Ok(Self::Nothing),
            Ok(Some(entry)) => Ok(match InForce::read(&entry.body) {
                Some(it) => Self::This(it),
                None => {
                    let sequence = entry.sequence;
                    Self::Unreadable(format!("this build cannot read the entry {sequence}"))
                }
            }),
            Err(NoEntry::Store(why)) if !matches!(why, StoreError::Sqlite(_)) => Err(why),
            Err(why) => Ok(Self::Unreadable(why.to_string())),
        }
    }
}

/// The digest of the points that may be commanded, in the order of their ids.
fn of_the_list(points: &[PointId]) -> Digest {
    let mut points = points.to_vec();
    points.sort_unstable();
    let points = points.iter().map(PointId::to_string);
    digest("allow_list", &points.collect())
}

/// The digest of the slot of each level, and of who confirmed them and when: the name, the seconds since 1970 and the
/// nanoseconds after that. Without a confirmation there is a null in its place.
fn of_the_table(table: &LevelTable) -> Digest {
    let slots = Level::ALL.map(|level| (level.code(), table.slot(level)));
    let confirmation = table.confirmation().map(|it| {
        // The file names no time before 1970.
        let since = it.at.duration_since(UNIX_EPOCH).unwrap_or_default();
        let by = it.by.reveal_personal();
        (by, since.as_secs(), since.subsec_nanos())
    });
    digest("level_table", &json!([slots, confirmation]))
}

/// The digest of `content` as JSON without spaces, behind the name of what it is. So the content of one part can never have
/// the digest of another.
fn digest(part: &str, content: &Json) -> Digest {
    Digest::of(json!([part, content]).to_string().as_bytes())
}

impl From<StoreError> for NotJournaled {
    fn from(why: StoreError) -> Self {
        Self::Store(why)
    }
}

impl fmt::Display for NotJournaled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (why, way_out): (&dyn fmt::Display, _) = match self {
            Self::Store(why) => (why, of_the_store(why)),
            // The size of an entry does not hang on the file.
            Self::NoEntry(why) => (
                why,
                "This version of the node cannot write it, so start another one",
            ),
            Self::Change(why) => (
                why,
                match why {
                    ChangeError::NotStored(why) => of_the_journal(why),
                    ChangeError::NotKnown(why) => of_the_store(why),
                },
            ),
        };
        write!(f, "{why}. {way_out}")
    }
}

impl Error for NotJournaled {}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::time::Duration;

    use kelva_base::clock::Clock;
    use kelva_points::command::PersonName;
    use proptest::collection::btree_set;
    use proptest::prelude::*;
    use proptest::sample::subsequence;

    use super::*;
    use crate::node::tests::building::{Folder, Log, boot, id, untrusted};

    fn stamps() -> Stamps {
        Stamps::new(Clock::system(), untrusted(), boot("first"), Some(1)).unwrap()
    }

    /// Those of a file that lets one point be commanded.
    fn unrecorded() -> Unrecorded {
        Unrecorded {
            node_file: Digest::of(b"the file"),
            says: FileAuthority {
                level_table: LevelTable::shipped(),
                allow_list: vec![id(1)],
                commands_per_minute: NonZeroU32::MIN,
            },
        }
    }

    /// The newest entry of the kind.
    fn last(writer: &mut Writer) -> StoredEntry {
        let kind = FileAuthorityChanged::KIND.name();
        let entry: Result<_, NoEntry> = writer.read(|moment| last_of_kind(moment, kind, u64::MAX));
        entry.unwrap().unwrap()
    }

    fn confirmed(table: LevelTable, by: &str, at: Duration) -> LevelTable {
        table.confirmed(PersonName::new(by).unwrap(), UNIX_EPOCH + at)
    }

    /// Whoever has the file can work a digest out again, with the text here. Another program has made these.
    #[test]
    fn a_digest_is_that_of_the_name_of_the_part_and_what_the_file_says_of_it() {
        let points = [id(2), id(1)];
        let moment = Duration::from_millis(1_797_690_600_500);
        let named = confirmed(LevelTable::shipped(), "Grace \"G\" M\u{fc}ller", moment);
        for (digest, expected) in [
            // ["allow_list",["pt_0000000000040g2081040g2081","pt_0000000000081040g2081040g2"]]
            (
                of_the_list(&points),
                "9255659b89dba0a213d3da90aa6762f3392277fb7d35588dc5bf8161a32c4187",
            ),
            // ["allow_list",[]]
            (
                of_the_list(&[]),
                "02bdbe5a04c8ca1c8bba094581882bc10d14641ed3d732a5a7b6a97633b05b11",
            ),
            // ["level_table",[[["emergency",7],["operator",8],["demand",10],["agent",12],["request",13],["sequence",14],
            // ["schedule",15]],null]], without the line break
            (
                of_the_table(&LevelTable::shipped()),
                "c22f5cc9e5e73c61e24b0e212fb8ef214528ff2720dfa79d501b158cd9921438",
            ),
            // The same with ["Grace \"G\" Müller",1797690600,500000000] in the place of null.
            (
                of_the_table(&named),
                "2665cb18983e4cc8c493c89c5a59dda9523845fa178bbde03db6db07800754e2",
            ),
        ] {
            assert_eq!(digest.to_string(), expected);
        }
    }

    prop_compose! {
        /// Any table that can be made, and whether somebody has confirmed it.
        fn tables()(
            slots in subsequence(vec![3_u8, 4, 7, 8, 9, 10, 11, 12, 13, 14, 15], 7),
            by in prop::option::of(("[a-c]{1,2}", 0..3_u64, 0..3_u32)),
        ) -> LevelTable {
            let table = LevelTable::new(slots.try_into().unwrap()).unwrap();
            match by {
                Some((by, seconds, nanos)) => confirmed(table, &by, Duration::new(seconds, nanos)),
                None => table,
            }
        }
    }

    proptest! {
        #[test]
        fn two_lists_have_one_digest_when_they_have_the_same_points_in_any_order(
            (points, shuffled) in btree_set(0..6_u8, 0..5).prop_flat_map(|points| {
                let points: Vec<_> = points.into_iter().map(id).collect();
                (Just(points.clone()), Just(points).prop_shuffle())
            }),
            others in btree_set(0..6_u8, 0..5),
        ) {
            prop_assert_eq!(of_the_list(&points), of_the_list(&shuffled));
            let others: Vec<_> = others.into_iter().map(id).collect();
            prop_assert_eq!(of_the_list(&others) == of_the_list(&shuffled), others == points);
        }

        /// No one of the two is ever the digest of a list.
        #[test]
        fn two_tables_have_one_digest_when_slots_person_and_moment_are_the_same(
            one in tables(),
            other in tables(),
        ) {
            prop_assert_eq!(of_the_table(&one) == of_the_table(&other), one == other);
            prop_assert_ne!(of_the_table(&one), of_the_list(&[]));
        }
    }

    /// The next entry repeats what is taken from this one.
    #[test]
    fn an_entry_counts_only_when_its_digests_and_its_number_can_be_read() {
        let good = json!({
            "allow_list": of_the_list(&[]).to_string(),
            "level_table": of_the_table(&LevelTable::shipped()).to_string(),
            "commands_per_minute": 60,
        });
        let read = |now: &Json| InForce::read(&json!({ "now": now, "before": 7 }).to_string());
        let with = |field: &str, value: Json| {
            let mut now = good.clone();
            now[field] = value;
            now
        };
        assert_eq!(json!(read(&good)), good);
        // The file of another build may name a higher one than that of this build.
        for most in [1, 601, u32::MAX] {
            let now = with("commands_per_minute", json!(most));
            assert_eq!(json!(read(&now)), now);
        }
        let digest = of_the_list(&[]).to_string();
        for field in ["allow_list", "level_table"] {
            for wrong in [
                json!(null),
                json!(""),
                json!(digest[1..]),
                json!(digest.to_uppercase()),
                json!(format!("{digest}\n")),
                json!([digest]),
            ] {
                assert_eq!(read(&with(field, wrong.clone())), None, "{field} {wrong}");
            }
        }
        for wrong in [
            json!(0),
            json!(-1),
            json!(1.5),
            json!(u64::from(u32::MAX) + 1),
            json!("60"),
            json!(null),
        ] {
            let now = with("commands_per_minute", wrong.clone());
            assert_eq!(read(&now), None, "{wrong}");
        }
        for body in ["", "null", "[]", "{}", &good.to_string()] {
            assert_eq!(InForce::read(body), None, "{body}");
        }
    }

    /// Its hash is right, so nobody has altered it.
    #[test]
    fn an_entry_that_only_another_build_can_read_is_followed_by_one_that_says_so() {
        let folder = Folder::new();
        let store = Store::open(&folder.store()).unwrap();
        let mut writer = store.writer(&[SHAPE, SUBJECT_SHAPE]).unwrap();
        let stamps = stamps();
        let mut now = InForce::of(&unrecorded().says);
        now.allow_list = "sha512:0".to_owned();
        let theirs = FileAuthorityChanged {
            node_file: String::new(),
            now,
            before: None,
            previous_unreadable: false,
        };
        let theirs = entry(stamps.now(), id(9), theirs).unwrap();
        writer.change(|change| append(change, &theirs)).unwrap();

        let log = Log::new();
        let says = unrecorded().record(&store, id(9), &stamps).unwrap();
        assert_eq!(says.allow_list, [id(1)]);
        let words = "ERROR the journal cannot say which allow list, level table and commands per minute the node went by \
                     before error=this build cannot read the entry 1";
        assert_eq!(log.with(""), [words]);
        let ours = last(&mut writer);
        assert_eq!(ours.sequence, 2);
        let ours: Json = serde_json::from_str(&ours.body).unwrap();
        let expected = json!({
            "node_file": Digest::of(b"the file").to_string(), "now": InForce::of(&unrecorded().says), "before": null,
            "previous_unreadable": true,
        });
        assert_eq!(ours, expected);
        unrecorded().record(&store, id(9), &stamps).unwrap();
        assert_eq!(last(&mut writer).sequence, 2);
        assert_eq!(log.with("").len(), 1);
    }

    /// Once the other program is closed, the next try has the entry, as the refusal says.
    #[test]
    fn a_store_that_another_program_keeps_busy_takes_the_entry_once_that_is_closed() {
        let folder = Folder::new();
        let (store, stamps) = (Store::open(&folder.store()).unwrap(), stamps());
        drop(store.writer(&[SHAPE, SUBJECT_SHAPE]).unwrap());
        let other = rusqlite::Connection::open(folder.store()).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let refused = unrecorded().record(&store, id(9), &stamps).unwrap_err();
        let not_stored = ChangeError::NotStored(StoreError::Busy.into());
        assert_eq!(refused, NotJournaled::Change(not_stored));
        let says = refused.to_string();
        let way_out = ". Close every other program that has the store open, and start the node again, which begins anew";
        assert!(says.ends_with(way_out), "{says}");
        drop(other);
        unrecorded().record(&store, id(9), &stamps).unwrap();
        let entry = last(&mut store.writer(&[SHAPE, SUBJECT_SHAPE]).unwrap());
        assert_eq!(entry.sequence, 1);
    }

    /// Nobody has looked at the entry when the store gives no answer, so nothing is told of it.
    #[test]
    fn an_error_of_the_store_itself_is_no_damaged_entry() {
        for why in [
            StoreError::Busy,
            StoreError::Full,
            StoreError::Gone,
            StoreError::NotOpen(Box::new(StoreError::Sqlite("disk I/O error".to_owned()))),
        ] {
            let found = Newest::of(Err(why.clone().into()));
            assert_eq!(found.err(), Some(why));
        }
        let malformed = StoreError::Sqlite("database disk image is malformed".to_owned());
        for why in [malformed.into(), NoEntry::OtherKind(7)] {
            let words = why.to_string();
            let found = Newest::of(Err(why)).unwrap();
            assert!(
                matches!(&found, Newest::Unreadable(it) if *it == words),
                "{found:?}"
            );
        }
    }

    /// The way out is that of the store or of the journal, whichever is in the way.
    #[test]
    fn a_refusal_says_what_a_person_does() {
        let (gone, busy) = (StoreError::Gone, StoreError::Busy);
        let unknown = NotJournaled::Change(ChangeError::NotKnown(StoreError::Full));
        let last = NotAppended::NoNumberLeft;
        for (why, way_out) in [
            (NotJournaled::Store(gone.clone()), of_the_store(&gone)),
            (
                NotJournaled::Change(ChangeError::NotStored(busy.clone().into())),
                of_the_store(&busy),
            ),
            (unknown, of_the_store(&StoreError::Full)),
            (
                NotJournaled::Change(ChangeError::NotStored(last.clone())),
                of_the_journal(&last),
            ),
            (
                NotJournaled::NoEntry(NotAnEntry::NoJson("node.file_authority.changed")),
                "This version of the node cannot write it, so start another one",
            ),
        ] {
            let says = why.to_string();
            assert!(says.ends_with(&format!(". {way_out}")), "{says}");
        }
    }
}
