//! That whatever is taken in stays as it is, that nothing is there twice, and what is refused.

mod altered;
mod at_once;
mod binding;
mod killed;
mod library;

use std::fs;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, SimulatedClock};
use kelva_base::id::{Id, Kind};
use kelva_base::journal::{Name, NodeService, Stamps, Who};
use kelva_base::store::{ChangeError, Store, Writer};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::program::{
    FileKind, LibraryRule, MAX_FILE, Program, ProgramKind, file, identities, program, program_of,
    revision, take_in,
};
use super::*;
use crate::author::Author;
use crate::binding::DeviceFault;
use crate::rule::ProgramIdentity;

/// When the first stamp is, in microseconds since 1970.
const START: i64 = 1_766_400_000_000_000;

/// An empty folder that is gone when the test ends.
pub(crate) struct Folder(PathBuf);

impl Folder {
    pub(crate) fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-runtime-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub(crate) fn file(&self) -> PathBuf {
        self.0.join("node.db")
    }

    /// Somebody with another program for the same file, whom no rule of a table stops.
    pub(crate) fn by_hand(&self, does: &str) {
        let other = Connection::open(self.file()).unwrap();
        let unchecked = "PRAGMA ignore_check_constraints = ON; PRAGMA foreign_keys = OFF;";
        other.execute_batch(&format!("{unchecked}{does}")).unwrap();
    }

    /// Makes the first page of this table or index one that nobody can read, as a disk does that fails.
    pub(crate) fn damages(&self, name: &str) {
        self.damages_page("SELECT rootpage FROM sqlite_schema WHERE name = ?", name);
    }

    /// The same for the page that `which` finds.
    fn damages_page(&self, which: &str, name: &str) {
        self.by_hand("PRAGMA wal_checkpoint(TRUNCATE)");
        let reader = Connection::open(self.file()).unwrap();
        let sql = format!("SELECT (({which}) - 1) * page_size FROM pragma_page_size");
        let at: i64 = reader.query_row(&sql, [name], |row| row.get(0)).unwrap();
        let file = fs::File::options().write(true).open(self.file()).unwrap();
        file.write_all_at(&[0xFF; 64], at.unsigned_abs()).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The id number `number` of its kind.
fn id<K: Kind>(number: u8) -> Id<K> {
    Id::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// What somebody takes in, whether the library has it or not.
#[derive(Clone, Copy)]
struct Made<'a> {
    bundle_id: &'a str,
    cxf: &'a [u8],
    card: &'a [u8],
    vectors: &'a [u8],
    content_id: &'a str,
    engine_version: &'a str,
}

const MADE: Made<'static> = Made {
    bundle_id: "TST-0001",
    cxf: b"{\"a\": \"source\"}",
    card: b"---\nseverity: 3\n---\n",
    vectors: b"{\"clock\": {}}",
    content_id: "a content id",
    engine_version: "0.13.0",
};

impl Made<'_> {
    /// The same with something else in it.
    fn with(mut self, sets: impl FnOnce(&mut Self)) -> Self {
        sets(&mut self);
        self
    }

    fn key(&self) -> ProgramKey {
        ProgramKey::of(self.cxf)
    }

    fn identity(&self) -> ProgramIdentity {
        ProgramIdentity {
            key: self.key(),
            content_id: self.content_id.replace(' ', "-"),
            engine_version: self.engine_version.to_owned(),
        }
    }

    /// The rule that has this identity.
    fn rule<'a>(&self, identity: &'a ProgramIdentity) -> Result<LibraryRule<'a>, Refused>
    where
        Self: 'a,
    {
        let files = (self.vectors, self.card);
        LibraryRule::from_parts(self.bundle_id, self.cxf, files, identity)
    }
}

/// The tables of a writer that stores records.
fn tables() -> Vec<Shape> {
    [&SHAPES[..], &[journal::SHAPE, journal::SUBJECT_SHAPE]].concat()
}

/// A node with its store.
struct Node {
    folder: Folder,
    writer: Writer,
    clock: SimulatedClock,
    stamps: Stamps,
}

impl Node {
    fn new() -> Self {
        Self::at(Folder::new())
    }

    /// One that has the rule for these tests.
    fn with_a_program() -> Self {
        let mut node = Self::new();
        node.takes_in(MADE, 1).unwrap();
        node
    }

    /// The one in this folder, as it starts.
    fn at(folder: Folder) -> Self {
        let store = Store::open(&folder.file()).unwrap();
        let start = Duration::from_micros(START.unsigned_abs());
        let clock = SimulatedClock::starting_at(UNIX_EPOCH + start);
        let trust = SimulatedTrust::untrusted().trust();
        let boot = BootId::new("boot-1").unwrap();
        Self {
            folder,
            writer: store.writer(&tables()).unwrap(),
            stamps: Stamps::new(clock.clock(), trust, boot, Some(7)).unwrap(),
            clock,
        }
    }

    fn restarted(self) -> Self {
        let Self { folder, writer, .. } = self;
        drop(writer);
        Self::at(folder)
    }

    fn by(&self) -> By {
        let service = NodeService::Node;
        By {
            actor: Actor::from(Who::Service { service, id: id(9) }),
            stamp: self.stamps.now(),
        }
    }

    /// Takes the rule in, with this id for a new program. Nothing of it stays when it is refused.
    fn takes_in(&mut self, made: Made<'_>, fresh: u8) -> Result<ProgramId, Refused> {
        let (identity, by) = (made.identity(), self.by());
        let rule = made.rule(&identity)?;
        self.changes(|change| take_in(change, &rule, id(fresh), &by))
    }

    fn changes<T>(
        &mut self,
        changes: impl FnOnce(&Transaction<'_>) -> Result<T, Refused>,
    ) -> Result<T, Refused> {
        self.writer.change(changes).map_err(|error| match error {
            ChangeError::NotStored(why) => why,
            ChangeError::NotKnown(why) => panic!("{why}"),
        })
    }

    fn read<T>(
        &mut self,
        reads: impl FnOnce(&Transaction<'_>) -> Result<T, Unreadable>,
    ) -> Result<T, Unreadable> {
        self.writer.read(reads)
    }

    /// The content of the file that came with this rule.
    fn file(&mut self, made: Made<'_>, kind: FileKind, content: &[u8]) -> Option<Vec<u8>> {
        let digest = Digest::of(content);
        let found = self.read(|moment| file(moment, made.key(), kind, digest));
        found.unwrap().map(|file| file.content)
    }

    /// How many rows the four tables of the programs have, in their order.
    fn rows(&self) -> [i64; 4] {
        let [programs, revisions, engines, files, ..] = SHAPES;
        self.rows_of([programs, revisions, engines, files])
    }

    fn rows_of<const N: usize>(&self, tables: [Shape; N]) -> [i64; N] {
        let reader = Connection::open(self.folder.file()).unwrap();
        tables.map(|shape| {
            let count = format!("SELECT count(*) FROM {}", shape.name);
            reader.query_row(&count, [], |row| row.get(0)).unwrap()
        })
    }

    /// The kind, the actor, the subject and the outcome of every entry in the journal, and its body.
    fn entries(&self) -> Vec<([String; 4], Value)> {
        let reader = Connection::open(self.folder.file()).unwrap();
        let sql = "SELECT kind, actor, subject, outcome, body FROM base_journal ORDER BY sequence";
        let mut query = reader.prepare(sql).unwrap();
        let entries = query.query_map([], |row| {
            let body: String = row.get("body")?;
            let head = ["kind", "actor", "subject", "outcome"].map(|name| row.get(name));
            let [kind, actor, subject, outcome] = head;
            let head = [kind?, actor?, subject?, outcome?];
            Ok((head, serde_json::from_str(&body).unwrap()))
        });
        entries.unwrap().map(Result::unwrap).collect()
    }
}

/// The id number `number` of a program, as text.
fn program_id(number: u8) -> String {
    id::<kelva_base::id::kind::Program>(number).to_string()
}

/// The id number `number` of a binding, as text.
fn binding_id(number: u8) -> String {
    id::<kelva_base::id::kind::Binding>(number).to_string()
}

/// The program that `made` is of, under this id.
fn program_with(id: ProgramId, made: Made<'_>) -> Program {
    Program {
        id,
        kind: ProgramKind::FaultRule,
        name: made.bundle_id.to_owned(),
        bundle_id: Some(made.bundle_id.to_owned()),
    }
}

#[test]
fn a_rule_that_is_taken_in_twice_is_one_program_with_one_revision_and_one_entry() {
    let mut node = Node::new();
    assert_eq!(node.takes_in(MADE, 1), Ok(id(1)));
    node.clock.advance(Duration::from_secs(60));
    assert_eq!(node.takes_in(MADE, 2), Ok(id(1)));
    let mut node = node.restarted();
    assert_eq!(node.takes_in(MADE, 3), Ok(id(1)));
    assert_eq!(node.rows(), [1, 1, 1, 2]);

    let expected = program_with(id(1), MADE);
    let found = node.read(|moment| program(moment, id(1)));
    assert_eq!(found, Ok(Some(expected.clone())));
    let found = node.read(|moment| program_of(moment, MADE.bundle_id));
    assert_eq!(found, Ok(Some(expected.clone())));
    let found = node.read(|moment| revision(moment, MADE.key()));
    let found = found.unwrap().unwrap();
    assert_eq!((found.key, found.program), (MADE.key(), expected));
    assert_eq!((&*found.cxf, found.taken_in_utc_us), (MADE.cxf, START));
    let found = node.read(|moment| identities(moment, MADE.key()));
    assert_eq!(found, Ok(vec![MADE.identity()]));

    let body = json!({
        "bundle_id": "TST-0001",
        "card": Digest::of(MADE.card).to_string(),
        "content_id": "a-content-id",
        "engine_version": "0.13.0",
        "kind": "fault_rule",
        "program_key": MADE.key().to_string(),
        "vectors": Digest::of(MADE.vectors).to_string(),
    });
    // The actor is the one that whoever called has named.
    let actor = id::<kelva_base::id::kind::Service>(9).to_string();
    let [kind, outcome] = ["runtime.program.stored", "applied"].map(str::to_owned);
    let head = [kind, actor, program_id(1), outcome];
    assert_eq!(node.entries(), [(head, body)]);
}

#[test]
fn what_the_node_does_not_have_is_no_error() {
    let mut node = Node::new();
    assert_eq!(node.read(|moment| program(moment, id(1))), Ok(None));
    assert_eq!(node.read(|moment| program_of(moment, "TST-0001")), Ok(None));
    assert_eq!(node.read(|moment| revision(moment, MADE.key())), Ok(None));
    assert_eq!(
        node.read(|moment| identities(moment, MADE.key())),
        Ok(vec![])
    );
    assert_eq!(node.file(MADE, FileKind::Card, MADE.card), None);
}

#[test]
fn a_corrected_card_is_a_second_file_of_the_same_revision_and_the_first_stays_readable() {
    let corrected = MADE.with(|it| it.card = b"---\nseverity: 2\n---\n");
    let mut node = Node::with_a_program();
    assert_eq!(node.takes_in(corrected, 2), Ok(id(1)));
    assert_eq!(node.rows(), [1, 1, 1, 3]);
    for card in [MADE.card, corrected.card] {
        let found = node.file(MADE, FileKind::Card, card);
        assert_eq!(found.as_deref(), Some(card));
    }
    // A card is no vector file, whatever its digest is.
    assert_eq!(node.file(MADE, FileKind::Vectors, MADE.card), None);
    assert_eq!(node.entries().len(), 1);
    // The library goes back to the first card.
    assert_eq!(node.takes_in(MADE, 3), Ok(id(1)));
    assert_eq!(node.rows(), [1, 1, 1, 3]);
}

#[test]
fn one_changed_byte_of_the_source_is_another_revision_of_the_same_program() {
    let changed = MADE.with(|it| it.cxf = b"{\"a\": \"sourcf\"}");
    let mut node = Node::with_a_program();
    assert_eq!(node.takes_in(changed, 2), Ok(id(1)));
    // The engine gave both the same content id, and they are two all the same.
    assert_eq!(node.rows(), [1, 2, 2, 4]);
    for made in [MADE, changed] {
        let found = node.read(|moment| revision(moment, made.key()));
        assert_eq!(found.unwrap().unwrap().cxf, made.cxf);
    }
    let entries = node.entries().into_iter();
    let keys = entries.map(|(_, body)| body["program_key"].clone());
    let expected = [MADE, changed].map(|made| json!(made.key().to_string()));
    assert_eq!(keys.collect::<Vec<_>>(), expected);
}

#[test]
fn another_version_of_the_engine_adds_what_it_calls_the_program_and_renames_nothing() {
    let later = ("another content id", "0.14.0");
    let later = MADE.with(|it| (it.content_id, it.engine_version) = later);
    let mut node = Node::with_a_program();
    assert_eq!(node.takes_in(later, 2), Ok(id(1)));
    assert_eq!(node.rows(), [1, 1, 2, 2]);
    let found = node.read(|moment| identities(moment, MADE.key()));
    assert_eq!(found, Ok(vec![MADE.identity(), later.identity()]));
    assert_eq!(node.entries().len(), 1);
}

#[test]
fn what_is_stored_is_never_written_over_and_a_refusal_leaves_nothing_behind() {
    let mut node = Node::with_a_program();
    let another = MADE.with(|it| it.bundle_id = "TST-0002");
    let new = another.with(|it| it.cxf = b"{}");
    let key = MADE.key();
    let program = Box::new(program_with(id(1), MADE));
    let other_program = Refused::SourceOfAnother { key, program };
    let other_content_id = Refused::OtherContentId {
        key,
        engine_version: "0.13.0".to_owned(),
    };
    // Its card is a new one, which has to be gone too.
    let renamed = MADE.with(|it| (it.content_id, it.card) = ("another content id", b""));
    let taken = Refused::IdTaken(id::<kelva_base::id::kind::Program>(1).into());
    for (made, fresh, why) in [
        (another, 2, &other_program),
        (renamed, 2, &other_content_id),
        (new, 1, &taken),
    ] {
        assert_eq!(node.takes_in(made, fresh).as_ref(), Err(why));
        assert_eq!((node.rows(), node.entries().len()), ([1, 1, 1, 2], 1));
    }

    // The other way round: the bundle of a stored program with the source of another one.
    node.takes_in(new, 2).unwrap();
    let swapped = MADE.with(|it| it.cxf = b"{}");
    let program = Box::new(program_with(id(2), new));
    let key = new.key();
    let refused = Refused::SourceOfAnother { key, program };
    assert_eq!(node.takes_in(swapped, 3), Err(refused));
    assert_eq!((node.rows(), node.entries().len()), ([2, 2, 2, 4], 2));
}

#[test]
fn a_rule_that_is_past_a_bound_or_whose_content_id_is_of_another_source_is_refused() {
    let mut node = Node::new();
    let longest = vec![b' '; MAX_FILE];
    let all = &*longest;
    let whole = MADE.with(|it| (it.cxf, it.card, it.vectors) = (all, all, all));
    assert_eq!(node.takes_in(whole, 1), Ok(id(1)));
    let found = node.read(|moment| revision(moment, whole.key()));
    assert_eq!(found.unwrap().unwrap().cxf, longest);
    assert_eq!(node.file(whole, FileKind::Card, &longest), Some(longest));

    let too_long = &*vec![b' '; MAX_FILE + 1];
    for (made, what) in [
        (MADE.with(|it| it.cxf = too_long), "CXF source"),
        (MADE.with(|it| it.card = too_long), "card"),
        (MADE.with(|it| it.vectors = too_long), "vector file"),
    ] {
        assert_eq!(node.takes_in(made, 2), Err(Refused::TooLong(what)));
    }

    let (long, longer) = ("i".repeat(256), "i".repeat(257));
    for word in ["", "two\nlines", "\u{202e}", &longer] {
        for (made, what) in [
            (MADE.with(|it| it.bundle_id = word), "id of the bundle"),
            (MADE.with(|it| it.content_id = word), "content id"),
            (
                MADE.with(|it| it.engine_version = word),
                "version of the engine",
            ),
        ] {
            assert_eq!(node.takes_in(made, 2), Err(Refused::NotAWord(what)));
        }
    }
    let long = Made {
        bundle_id: &long,
        content_id: &long,
        engine_version: &long,
        ..MADE
    };
    assert_eq!(node.takes_in(long, 2), Ok(id(2)));
    let found = node.read(|moment| identities(moment, MADE.key()));
    assert_eq!(found, Ok(vec![long.identity()]));

    let of_another = MADE.with(|it| it.cxf = b"{}").identity();
    let refused = Refused::OtherSource(of_another.key, MADE.key());
    assert_eq!(MADE.rule(&of_another).err(), Some(refused));
}

#[test]
fn every_error_says_in_words_what_is_wrong_and_which_record_it_is_about() {
    let (key, other) = (MADE.key(), ProgramKey::of(b"{}"));
    let [key_text, other_text] = [key, other].map(|key| key.to_string());
    let by_id = Record::Program(id(1));
    for (record, name) in [
        (by_id.clone(), program_id(1)),
        (Record::ProgramOf("TST-0001".to_owned()), "TST-0001".into()),
        (Record::SomeProgram, "whose id cannot be read".into()),
        (Record::Revision(key), key_text.clone()),
        (Record::ContentId(key), key_text.clone()),
        (Record::File(key), key_text.clone()),
        (Record::Binding(id(1)), binding_id(1)),
        (Record::NewestBinding, "the newest binding".into()),
    ] {
        let altered = Unreadable::Altered(record.clone()).to_string();
        assert!(altered.contains(&name) && altered.contains("not as it was stored"));
        let gone = Refused::from(Unreadable::Gone(record)).to_string();
        assert!(gone.contains(&name) && gone.contains("gone"), "{gone}");
    }
    let engine_version = "0.13.0".to_owned();
    let program = Box::new(program_with(id(1), MADE));
    let other_program = Refused::SourceOfAnother { key, program };
    let other_content_id = Refused::OtherContentId {
        key,
        engine_version,
    };
    let taken = Refused::IdTaken(id::<kelva_base::id::kind::Program>(1).into());
    for (refused, names) in [
        (Refused::TooLong("card"), ["card", "1048576"]),
        (Refused::NotAWord("content id"), ["content id", "256"]),
        (Refused::OtherSource(other, key), [&*other_text, &*key_text]),
        (other_program, ["TST-0001", &key_text]),
        (other_content_id, ["0.13.0", &key_text]),
        (taken, [&*program_id(1), "already"]),
        (Refused::NoRevision(key), ["no program revision", &key_text]),
        (Refused::NotTheNewest, ["another binding", "newest"]),
        (Refused::NoAuthor, ["person", "file"]),
        (Refused::NoNumberLeft, ["newest binding", "highest number"]),
        (NotAppended::NoNumberLeft.into(), ["journal", "entry"]),
    ] {
        let text = refused.to_string();
        assert!(names.iter().all(|name| text.contains(name)), "{text}");
    }
}

#[test]
fn a_source_and_a_file_are_in_no_debug_text() {
    let mut node = Node::with_a_program();
    let found = node.read(|moment| revision(moment, MADE.key())).unwrap();
    let digest = Digest::of(MADE.card);
    let card = node.read(|moment| file(moment, MADE.key(), FileKind::Card, digest));
    let (key, bytes) = (MADE.key().to_string(), format!("bytes: {}", MADE.cxf.len()));
    let shown = format!("{found:?} {card:?}");
    for part in [key, bytes, digest.to_string()] {
        assert!(shown.contains(&part), "{shown}");
    }
    for part in ["source", "severity"] {
        // Neither as text nor as the numbers of its bytes.
        let numbers = format!("{:?}", part.as_bytes());
        assert!(!shown.contains(part) && !shown.contains(numbers.trim_matches(['[', ']'])));
    }
}

#[test]
fn the_name_of_a_person_is_in_no_text_of_who_approved_or_stored_something() {
    const PERSON: &str = "Ada Example";
    let (id, name) = (id(3), Name::new(PERSON).unwrap());
    let actor = Actor::from(Who::Person {
        id,
        name: name.clone(),
    });
    let pass = DeviceFault::Pass {
        reason: kelva_points::text::FieldText::new("It judges the sensor"),
        approved_by: Author::Person { id, name },
    };
    let stamp = Node::new().by().stamp;
    let by = By { actor, stamp };
    for text in [format!("{pass:?}"), format!("{by:?}")] {
        assert!(!text.contains("Ada"), "{text}");
        // It says which person it was.
        assert!(text.contains(&id.to_string()), "{text}");
    }
}
