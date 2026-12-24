//! The programs, their revisions, and the files beside each.

use std::fmt;

use kelva_base::digest::Digest;
use kelva_base::id::ProgramId;
use kelva_base::store::Shape;
use open_control_library::Bundle;
use rusqlite::types::Value as Sql;
use rusqlite::{Params, Transaction};

use super::row::{Table, blob, text_in};
use super::{By, Record, Refused, Unreadable, digest_of};
use crate::journal::ProgramStored;
use crate::rule::{ProgramIdentity, ProgramKey};

/// The most bytes in the source of a program and in each file beside it. The largest of the library has 203 KB.
pub const MAX_FILE: usize = 1024 * 1024;

/// The most versions of the engine that a revision has a content id of. No node lives to see as many.
pub const MAX_ENGINES: usize = 256;

/// The most bytes in every other text here.
const MAX_WORD: usize = 256;

/// The programs. Only one that came from the library has the id of a bundle.
pub(super) const PROGRAMS: Table = Table {
    shape: Shape {
        name: "runtime_program",
        table: "\
CREATE TABLE runtime_program (
    id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('fault_rule')),
    name TEXT NOT NULL,
    bundle_id TEXT,
    row_digest BLOB NOT NULL CHECK (length(row_digest) = 32)
) STRICT",
        indexes: &[
            (
                "runtime_program_by_bundle",
                "CREATE UNIQUE INDEX runtime_program_by_bundle ON runtime_program (bundle_id)",
            ),
            (
                "runtime_program_by_id",
                "CREATE UNIQUE INDEX runtime_program_by_id ON runtime_program (id)",
            ),
        ],
    },
    columns: &["id", "kind", "name", "bundle_id", "row_digest"],
    longest: MAX_WORD,
};

/// The revisions, each under the SHA-256 of its source.
pub(super) const REVISIONS: Table = Table {
    shape: Shape {
        name: "runtime_program_revision",
        table: "\
CREATE TABLE runtime_program_revision (
    program_key BLOB NOT NULL CHECK (length(program_key) = 32),
    program TEXT NOT NULL REFERENCES runtime_program (id),
    taken_in_utc_us INTEGER NOT NULL,
    row_digest BLOB NOT NULL CHECK (length(row_digest) = 32),
    cxf BLOB NOT NULL
) STRICT",
        indexes: &[(
            "runtime_program_revision_by_key",
            "CREATE UNIQUE INDEX runtime_program_revision_by_key ON runtime_program_revision (program_key)",
        )],
    },
    columns: &[
        "program_key",
        "program",
        "taken_in_utc_us",
        "row_digest",
        "cxf",
    ],
    longest: MAX_FILE,
};

/// What each version of the engine calls a revision.
pub(super) const ENGINES: Table = Table {
    shape: Shape {
        name: "runtime_program_engine",
        table: "\
CREATE TABLE runtime_program_engine (
    program_key BLOB NOT NULL REFERENCES runtime_program_revision (program_key),
    engine_version TEXT NOT NULL,
    content_id TEXT NOT NULL,
    row_digest BLOB NOT NULL CHECK (length(row_digest) = 32),
    PRIMARY KEY (program_key, engine_version)
) STRICT, WITHOUT ROWID",
        indexes: &[],
    },
    columns: &["program_key", "engine_version", "content_id", "row_digest"],
    longest: MAX_WORD,
};

/// The cards and the vectors that came with a revision.
pub(super) const FILES: Table = Table {
    shape: Shape {
        name: "runtime_program_file",
        table: "\
CREATE TABLE runtime_program_file (
    program_key BLOB NOT NULL REFERENCES runtime_program_revision (program_key),
    kind TEXT NOT NULL CHECK (kind IN ('card', 'vectors')),
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    row_digest BLOB NOT NULL CHECK (length(row_digest) = 32),
    content BLOB NOT NULL
) STRICT",
        indexes: &[(
            "runtime_program_file_by_digest",
            "CREATE UNIQUE INDEX runtime_program_file_by_digest ON runtime_program_file (program_key, kind, digest)",
        )],
    },
    columns: &["program_key", "kind", "digest", "row_digest", "content"],
    longest: MAX_FILE,
};

/// What a program is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ProgramKind {
    /// A fault rule: it writes to no equipment.
    FaultRule,
}

impl ProgramKind {
    /// Its one spelling in the store.
    const fn code(self) -> &'static str {
        match self {
            Self::FaultRule => "fault_rule",
        }
    }
}

/// A program: something that a person knows by its name, whatever its revisions are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Its id, for good.
    pub id: ProgramId,
    /// What it is.
    pub kind: ProgramKind,
    /// What it is called. For a program of the library that is the id of the bundle.
    pub name: String,
    /// The id of the library's bundle that it came from, such as `AHU-0039`.
    pub bundle_id: Option<String>,
}

/// A revision of a program, as it was taken in. Its debug form does not show the source.
#[derive(Clone, PartialEq, Eq)]
pub struct ProgramRevision {
    /// The SHA-256 of the source.
    pub key: ProgramKey,
    /// The program that it is of.
    pub program: Program,
    /// When it was taken in, in microseconds since 1970 as [a stamp](kelva_base::journal::Stamp::at_utc_us) has them.
    pub taken_in_utc_us: i64,
    /// The CXF source, byte for byte.
    pub cxf: Vec<u8>,
}

/// What a file beside a revision is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    /// The card: what the rule means, its severity and its timers.
    Card,
    /// The vectors: its scenarios, and what has to come of each.
    Vectors,
}

impl FileKind {
    /// Its one spelling in the store.
    const fn code(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::Vectors => "vectors",
        }
    }
}

/// A file that came with the source of a revision. Its debug form does not show what is in it.
#[derive(Clone, PartialEq, Eq)]
pub struct ProgramFile {
    /// What it is.
    pub kind: FileKind,
    /// The SHA-256 of its content.
    pub digest: Digest,
    /// Its bytes.
    pub content: Vec<u8>,
}

impl fmt::Debug for ProgramRevision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProgramRevision")
            .field("key", &self.key)
            .field("program", &self.program)
            .field("taken_in_utc_us", &self.taken_in_utc_us)
            .field("bytes", &self.cxf.len())
            .finish()
    }
}

impl fmt::Debug for ProgramFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProgramFile")
            .field("kind", &self.kind)
            .field("digest", &self.digest)
            .field("bytes", &self.content.len())
            .finish()
    }
}

/// A fault rule as the library hands it out, with what the engine of this build calls its program: all that the node keeps
/// of it. Make it before the change, because it works the digests out.
pub struct LibraryRule<'a> {
    bundle_id: &'a str,
    identity: &'a ProgramIdentity,
    cxf: &'a [u8],
    files: [(FileKind, Digest, &'a [u8]); 2],
}

impl<'a> LibraryRule<'a> {
    /// The rule of `bundle`, of whose graph the engine says `identity`.
    ///
    /// # Errors
    ///
    /// [`Refused::TooLong`], [`Refused::NotAWord`], and [`Refused::OtherSource`] when `identity` is that of another
    /// graph.
    pub fn of(bundle: &Bundle, identity: &'a ProgramIdentity) -> Result<Self, Refused> {
        let files = (bundle.vectors(), bundle.card().as_bytes());
        Self::from_parts(bundle.id(), bundle.graph(), files, identity)
    }

    pub(super) fn from_parts(
        bundle_id: &'a str,
        cxf: &'a [u8],
        (vectors, card): (&'a [u8], &'a [u8]),
        identity: &'a ProgramIdentity,
    ) -> Result<Self, Refused> {
        for (what, bytes) in [
            ("CXF source", cxf),
            ("vector file", vectors),
            ("card", card),
        ] {
            if bytes.len() > MAX_FILE {
                return Err(Refused::TooLong(what));
            }
        }
        for (what, word) in [
            ("id of the bundle", bundle_id),
            ("content id", &identity.content_id),
            ("version of the engine", &identity.engine_version),
        ] {
            let is_visible = word.bytes().all(|byte| byte.is_ascii_graphic());
            if !(1..=MAX_WORD).contains(&word.len()) || !is_visible {
                return Err(Refused::NotAWord(what));
            }
        }
        let key = ProgramKey::of(cxf);
        if key != identity.key {
            return Err(Refused::OtherSource(identity.key, key));
        }
        let files = [(FileKind::Card, card), (FileKind::Vectors, vectors)];
        Ok(Self {
            bundle_id,
            identity,
            cxf,
            files: files.map(|(kind, content)| (kind, Digest::of(content), content)),
        })
    }
}

/// Takes a rule in, inside `change`: the program of the bundle, the revision with this source, what this engine calls it,
/// the card and the vectors. What is there already stays as it is, so the same rule a second time gives the same program
/// and adds nothing.
///
/// `fresh` was minted for this call. It is the id of the program from now on when the bundle has none yet.
///
/// # Errors
///
/// [`Refused`]. The change is to be given up then.
pub fn take_in(
    change: &Transaction<'_>,
    rule: &LibraryRule<'_>,
    fresh: ProgramId,
    by: &By,
) -> Result<ProgramId, Refused> {
    let key = rule.identity.key;
    let stored = revision(change, key)?.map(|stored| stored.program);
    let is_new = stored.is_none();
    let program = match stored {
        Some(stored) if stored.bundle_id.as_deref() == Some(rule.bundle_id) => stored.id,
        Some(stored) => {
            return Err(Refused::SourceOfAnother {
                key,
                program: stored.into(),
            });
        }
        None => {
            let id = match program_of(change, rule.bundle_id)? {
                Some(known) => known.id,
                None => add_program(change, rule.bundle_id, fresh)?,
            };
            let row = [
                blob(&digest_of(key)),
                id.to_string().into(),
                by.stamp.at_utc_us().into(),
            ];
            let row = REVISIONS.sealed(row);
            REVISIONS.insert(change, row.chain([rule.cxf.to_vec().into()]))?;
            id
        }
    };

    let engine_version = &rule.identity.engine_version;
    // Only the row of this engine: a damaged one of another version is no reason to run nothing.
    let which = "WHERE program_key = ? AND engine_version = ?";
    let stored = read_identities(change, key, which, (key.as_bytes(), engine_version), 1)?;
    match stored.first() {
        Some(stored) if stored.content_id == rule.identity.content_id => {}
        Some(_) => {
            return Err(Refused::OtherContentId {
                key,
                engine_version: engine_version.clone(),
            });
        }
        None => {
            let content_id = rule.identity.content_id.clone().into();
            let row = [
                blob(&digest_of(key)),
                engine_version.clone().into(),
                content_id,
            ];
            ENGINES.insert(change, ENGINES.sealed(row))?;
        }
    }

    for (kind, digest, content) in rule.files {
        if file(change, key, kind, digest)?.is_none() {
            let kind = kind.code().to_owned().into();
            let row = [blob(&digest_of(key)), kind, blob(&digest)];
            FILES.insert(change, FILES.sealed(row).chain([content.to_vec().into()]))?;
        }
    }

    if is_new {
        let [(_, card, _), (_, vectors, _)] = rule.files;
        let stored = ProgramStored {
            bundle_id: rule.bundle_id,
            card: card.to_string(),
            content_id: &rule.identity.content_id,
            engine_version,
            kind: ProgramKind::FaultRule.code(),
            program_key: key.to_string(),
            vectors: vectors.to_string(),
        };
        by.append(change, program, stored)?;
    }
    Ok(program)
}

/// Adds the program of a bundle that has none, as far as the index of the bundles knows.
fn add_program(
    change: &Transaction<'_>,
    bundle_id: &str,
    id: ProgramId,
) -> Result<ProgramId, Refused> {
    is_without_a_program(change, bundle_id)?;
    if program(change, id)?.is_some() {
        return Err(Refused::IdTaken(id.into()));
    }
    let kind = ProgramKind::FaultRule.code().to_owned();
    let name = bundle_id.to_owned();
    let row = [
        id.to_string().into(),
        kind.into(),
        name.clone().into(),
        name.into(),
    ];
    PROGRAMS.insert(change, PROGRAMS.sealed(row))?;
    Ok(id)
}

/// Looks at every program before a bundle gets one: the row of the one that it has can have been altered so that nobody
/// finds it by the bundle, or be gone. A second program would come of that, for good.
fn is_without_a_program(change: &Transaction<'_>, bundle_id: &str) -> Result<(), Unreadable> {
    let of = |id: Option<ProgramId>| id.map_or(Record::SomeProgram, Record::Program);
    // Not by an index, which can have lost the row.
    PROGRAMS.each(change, "NOT INDEXED", [], |row| {
        let id = text_in(&row[0]).and_then(|id| id.parse().ok());
        let program = read_program(row).ok_or(Unreadable::Altered(of(id)))?;
        if program.bundle_id.as_deref() == Some(bundle_id) {
            return Err(Unreadable::Altered(Record::ProgramOf(bundle_id.to_owned())));
        }
        Ok(())
    })?;
    let orphans = "WHERE NOT EXISTS (SELECT 1 FROM runtime_program WHERE id = program)";
    let Some(orphan) = REVISIONS.rows(change, orphans, [], 1)?.pop() else {
        return Ok(());
    };
    let orphan = REVISIONS.opened(orphan);
    let id = orphan.and_then(|([_, program, _], _)| text_in(&program)?.parse().ok());
    Err(Unreadable::Gone(of(id)))
}

/// The program with this id, or `None` when there is none.
///
/// # Errors
///
/// [`Unreadable`].
pub fn program(moment: &Transaction<'_>, id: ProgramId) -> Result<Option<Program>, Unreadable> {
    find_program(moment, "id", &id.to_string(), Record::Program(id))
}

/// The program of the library's bundle with this id, such as `AHU-0039`. `None` when no rule of it was taken in.
///
/// # Errors
///
/// [`Unreadable`].
pub fn program_of(moment: &Transaction<'_>, bundle: &str) -> Result<Option<Program>, Unreadable> {
    let record = Record::ProgramOf(bundle.to_owned());
    find_program(moment, "bundle_id", bundle, record)
}

fn find_program(
    moment: &Transaction<'_>,
    column: &str,
    name: &str,
    record: Record,
) -> Result<Option<Program>, Unreadable> {
    let which = format!("WHERE {column} = ?");
    let Some(row) = PROGRAMS.rows(moment, &which, [name], 1)?.pop() else {
        return Ok(None);
    };
    let program = read_program(row);
    program.map(Some).ok_or(Unreadable::Altered(record))
}

/// The program with this row, when that is as it was stored.
fn read_program(row: Vec<Sql>) -> Option<Program> {
    let ([id, kind, name, bundle_id], _) = PROGRAMS.opened(row)?;
    let kind = text_in(&kind)?;
    Some(Program {
        id: text_in(&id)?.parse().ok()?,
        kind: Some(ProgramKind::FaultRule).filter(|it| it.code() == kind)?,
        name: text_in(&name)?.to_owned(),
        bundle_id: text_in(&bundle_id).map(str::to_owned),
    })
}

/// The program revision with this key, or `None` when the node has none.
///
/// # Errors
///
/// [`Unreadable`], also when the source is another one than the key names.
pub fn revision(
    moment: &Transaction<'_>,
    key: ProgramKey,
) -> Result<Option<ProgramRevision>, Unreadable> {
    let which = "WHERE program_key = ?";
    let Some(row) = REVISIONS.rows(moment, which, [key.as_bytes()], 1)?.pop() else {
        return Ok(None);
    };
    let read = |row| {
        let ([_, program, at], cxf) = REVISIONS.opened(row)?;
        let cxf = bytes(cxf).filter(|cxf| ProgramKey::of(cxf) == key)?;
        let program: ProgramId = text_in(&program)?.parse().ok()?;
        Some((program, integer(&at)?, cxf))
    };
    let (id, taken_in_utc_us, cxf) = read(row).ok_or(Unreadable::Altered(Record::Revision(key)))?;
    let program = program(moment, id)?;
    Ok(Some(ProgramRevision {
        key,
        program: program.ok_or(Unreadable::Gone(Record::Program(id)))?,
        taken_in_utc_us,
        cxf,
    }))
}

/// What each version of the engine calls the program revision with this key, in the order of the versions as text.
///
/// # Errors
///
/// [`Unreadable`], also when there are more than [`MAX_ENGINES`].
pub fn identities(
    moment: &Transaction<'_>,
    key: ProgramKey,
) -> Result<Vec<ProgramIdentity>, Unreadable> {
    let which = "WHERE program_key = ? ORDER BY engine_version";
    let found = read_identities(moment, key, which, [key.as_bytes()], MAX_ENGINES + 1)?;
    if found.len() > MAX_ENGINES {
        return Err(Unreadable::Altered(Record::ContentId(key)));
    }
    Ok(found)
}

fn read_identities(
    moment: &Transaction<'_>,
    key: ProgramKey,
    which: &str,
    values: impl Params,
    most: usize,
) -> Result<Vec<ProgramIdentity>, Unreadable> {
    let rows = ENGINES.rows(moment, which, values, most)?;
    let identity = |row| {
        let ([_, engine_version, content_id], _) = ENGINES.opened(row)?;
        Some(ProgramIdentity {
            key,
            content_id: text_in(&content_id)?.to_owned(),
            engine_version: text_in(&engine_version)?.to_owned(),
        })
    };
    let identities = rows.into_iter().map(identity).collect::<Option<_>>();
    identities.ok_or(Unreadable::Altered(Record::ContentId(key)))
}

/// The card or the vectors with this digest that came with the program revision with this key, or `None` when none did.
///
/// # Errors
///
/// [`Unreadable`], also when the file has another content than its digest names.
pub fn file(
    moment: &Transaction<'_>,
    key: ProgramKey,
    kind: FileKind,
    digest: Digest,
) -> Result<Option<ProgramFile>, Unreadable> {
    let which = "WHERE program_key = ? AND kind = ? AND digest = ?";
    let values = (key.as_bytes(), kind.code(), digest.as_bytes());
    let Some(row) = FILES.rows(moment, which, values, 1)?.pop() else {
        return Ok(None);
    };
    let (_, content) = FILES.opened::<3>(row).unzip();
    let content = content.and_then(bytes);
    let content = content.filter(|content| Digest::of(content) == digest);
    let content = content.ok_or(Unreadable::Altered(Record::File(key)))?;
    Ok(Some(ProgramFile {
        kind,
        digest,
        content,
    }))
}

/// The bytes in the last column of a row.
fn bytes(content: Vec<Sql>) -> Option<Vec<u8>> {
    match content.into_iter().next()? {
        Sql::Blob(bytes) => Some(bytes),
        _ => None,
    }
}

const fn integer(value: &Sql) -> Option<i64> {
    match value {
        Sql::Integer(number) => Some(*number),
        _ => None,
    }
}
