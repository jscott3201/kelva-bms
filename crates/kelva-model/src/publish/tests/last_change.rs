//! That the last change of a row is found and is said to be that of the right one, or that nobody can say.

use std::cell::Cell;
use std::ops::Range;

use kelva_base::digest::Digest;
use kelva_base::journal::{Actor, Mark, Name, NodeService, Who};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use rusqlite::Transaction;

use super::node_file::publishes;
use super::rolled_back::roll_back;
use super::*;
use crate::draft::tests::{leads_to, lost, text_id};
use crate::draft::{Publishing, publication};
use crate::revision::last_change::{Left, last_changes_by};
use crate::revision::section_parts::PartName;
use crate::revision::tests::by_hand;
use crate::revision::{ChangedBy, Digests, LastChange, Unreadable};
use crate::rows::RowId;
use crate::section::Section;

/// Who publishes: a person, or the node file with the digest of this number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Person,
    File(u8),
}
use By::{File, Person};

const fn digest_of(file: u8) -> Digest {
    Digest::from_bytes([file; 32])
}

const NOT_KNOWN: LastChange = LastChange {
    site_revision: None,
    by: ChangedBy::NobodyCanSay,
};

/// The answer for a row that this one has changed in this revision.
fn changed(site_revision: u64, by: By) -> LastChange {
    let by = match by {
        Person => ChangedBy::SomebodyElse,
        File(number) => ChangedBy::NodeFile(digest_of(number)),
    };
    LastChange {
        site_revision: Some(site_revision),
        by,
    }
}

/// The answer when only the revision is known.
fn by_nobody(site_revision: u64) -> LastChange {
    LastChange {
        site_revision: Some(site_revision),
        by: ChangedBy::NobodyCanSay,
    }
}

/// A site whose revisions were all published draft by draft: the revision 1 from the draft 1, and so on.
struct History {
    site: Site,
    publisher: Publisher,
    revisions: u8,
}

impl History {
    fn on(site: Site) -> Self {
        let publisher = willing(&site);
        Self {
            site,
            publisher,
            revisions: 0,
        }
    }

    fn of(revisions: &[(By, Value)]) -> Self {
        let mut history = Self::on(Site::empty());
        for (by, changes) in revisions {
            history.publishes(*by, changes);
        }
        history
    }

    /// The draft is of the one who publishes it.
    fn publishes(&mut self, by: By, changes: &Value) -> Published {
        self.revisions += 1;
        let opens = match by {
            Person => self.site.by(),
            File(_) => self.site.by_the_file(),
        };
        let draft = self.site.opens(self.revisions, &opens);
        self.site.change(draft, changes);
        self.publishes_last(by)
    }

    /// A person takes these revisions back.
    fn rolls_back(&mut self, [first, last]: [usize; 2]) -> Published {
        self.revisions += 1;
        let (draft, person) = (id(self.revisions), self.site.by().actor);
        let back = roll_back(&self.publisher, &person, draft, first as u64, last as u64);
        assert_eq!(back.unwrap().draft.map(|it| it.id), Some(draft));
        self.publishes_last(Person)
    }

    fn publishes_last(&self, by: By) -> Published {
        let plan = self.publisher.plan(id(self.revisions)).unwrap();
        let person = self.site.by().actor;
        let by = match by {
            Person => PublishedBy::Actor(&person),
            File(number) => PublishedBy::NodeFile {
                id: id(7),
                digest: digest_of(number),
            },
        };
        publishes(&self.publisher, &plan, by).unwrap()
    }

    fn head(&mut self) -> Digests {
        let head = self.site.writer.read(revision::head_record).unwrap();
        head.unwrap().digests
    }

    /// Goes as far as this, and says how much of it is left.
    fn asks_with(&mut self, mut left: Left, rows: &[RowId]) -> (Vec<LastChange>, Left) {
        let (head, writer) = (self.head(), &mut self.site.writer);
        let ask = |moment: &Transaction<'_>| {
            let found = last_changes_by(&RULES, &mut left, moment, &head, rows)?;
            Ok::<_, StoreError>(rows.iter().map(|row| found[row]).collect())
        };
        (writer.read(ask).unwrap(), left)
    }

    fn asks(&mut self, rows: &[RowId]) -> Vec<LastChange> {
        self.asks_with(Left::AT_FIRST, rows).0
    }

    /// Writes the entry of a publication, without publishing.
    fn writes(&mut self, what: &ToPublish, revision: &Digests, by: &Publishing) {
        let stamp = self.site.stamps.now();
        let entry = publication(what, revision, None, (by, None, stamp)).unwrap();
        let stored = self
            .site
            .writer
            .change(|change| journal::append(change, &entry));
        assert!(stored.is_ok(), "{stored:?}");
    }

    fn does(&self, does: &str) {
        let unchecked = "PRAGMA ignore_check_constraints = ON; PRAGMA foreign_keys = OFF;";
        by_hand(&self.site.folder, &format!("{unchecked}{does}"));
    }
}

fn row(record: &str, key: &str) -> RowId {
    let (record, key) = (record.to_owned(), key.to_owned());
    RowId { record, key }
}

fn points(numbers: Range<u8>) -> Vec<RowId> {
    numbers.map(|number| row("point", &pt(number))).collect()
}

fn point(number: u8, name: &str) -> Value {
    json!(["point", pt(number), { "name": name }])
}

fn no_point(number: u8) -> Value {
    json!(["point", pt(number), null])
}

/// One point that a person has made and the node file has changed since.
fn changed_by_the_file() -> History {
    History::of(&[
        (Person, json!([point(1, "Fan")])),
        (File(1), json!([point(1, "Blower")])),
    ])
}

#[test]
fn a_row_has_the_revision_that_changed_it_last_and_whose_that_is() {
    let all: Vec<_> = (1..6).map(|number| point(number, "Fan")).collect();
    let mut site = History::of(&[
        (Person, json!(all)),
        (
            File(1),
            json!([point(1, "Blower"), no_point(2), point(3, "Blower")]),
        ),
        // One is changed back.
        (
            Person,
            json!([point(3, "Fan"), ["role", "operator", { "rights": ["read"] }]]),
        ),
        // One comes again as it was.
        (File(2), json!([point(2, "Fan"), point(6, "Pump")])),
        (Person, json!([no_point(5)])),
    ]);
    let mut rows = points(1..8);
    rows.extend([row("role", "operator"), row("sensor", &pt(1))]);
    let expected = [
        changed(2, File(1)),
        changed(4, File(2)),
        changed(3, Person),
        changed(1, Person),
        // It is not there any more.
        changed(5, Person),
        changed(4, File(2)),
        // Nobody has ever had this one, nor a record of the last name.
        NOT_KNOWN,
        changed(3, Person),
        NOT_KNOWN,
    ];
    assert_eq!(site.asks(&rows), expected);
    assert_eq!(site.asks(&[]), []);
    // One alone, and an older revision than the head.
    assert_eq!(site.asks(&rows[1..2]), expected[1..2]);
    let of_the_third = site.site.writer.read(|moment| {
        let third = revision::read_record(moment, 3)?.digests;
        let found = revision::last_changes(moment, &third, &rows)?;
        Ok::<_, Unreadable>([found[&rows[1]], found[&rows[4]], found[&rows[5]]])
    });
    let expected = [changed(2, File(1)), changed(1, Person), NOT_KNOWN];
    assert_eq!(of_the_third.unwrap(), expected);
}

/// The name is somebody's text. The id is not compared with anything: the site gives the node file another one when the
/// row that had it is damaged.
#[test]
fn only_the_service_of_the_node_file_is_the_node_file() {
    let name = || Name::new(NodeService::NodeFile.name()).unwrap();
    let person = |id, name| Who::Person { id, name };
    let service = |service| Who::Service { service, id: id(7) };
    let others = [
        person(id(7), name()),
        Who::PersonAsNamed(name()),
        service(NodeService::Node),
        service(NodeService::EventRecorder),
    ];
    let mut others = others.map(Actor::from);
    others[0].session = Some(Mark::new("session-4").unwrap());
    let others = others
        .iter()
        .map(|it| (PublishedBy::Actor(it), changed(2, Person)));
    let file = |number| PublishedBy::NodeFile {
        id: id(number),
        digest: digest_of(1),
    };
    let files = [7, 8].map(|number| (file(number), changed(2, File(1))));
    for (by, expected) in others.chain(files) {
        let mut site = History::of(&[(Person, json!([point(1, "Fan")]))]);
        let opens = match by {
            PublishedBy::Actor(_) => site.site.by(),
            PublishedBy::NodeFile { .. } => site.site.by_the_file(),
        };
        let draft = site.site.opens(2, &opens);
        site.site.change(draft, &json!([point(1, "Blower")]));
        let plan = site.publisher.plan(id(2)).unwrap();
        publishes(&site.publisher, &plan, by).unwrap();
        assert_eq!(site.asks(&points(1..2)), [expected], "{by:?}");
    }
}

/// Each doubt leaves the revision, which the sections say, and takes the author away.
#[test]
fn an_entry_that_is_not_as_it_was_written_is_nobodys() {
    const ENTRY: &str = "kind = 'model.revision.published' AND subject = (SELECT id FROM model_draft WHERE site_revision = 2)";
    let of = |does: &str| does.replace("ENTRY", ENTRY);
    for does in [
        of("DELETE FROM base_journal WHERE ENTRY"),
        of("UPDATE base_journal SET kind = 'model.draft.opened' WHERE ENTRY"),
        of("UPDATE base_journal SET subject = 'dr_x' WHERE ENTRY"),
        of("UPDATE base_journal SET sequence = -1 WHERE ENTRY"),
        of("UPDATE base_journal SET sequence = 99 WHERE ENTRY"),
        of("UPDATE base_journal SET actor_name = 'J. Meyer', actor_kind = 'person' WHERE ENTRY"),
        of("UPDATE base_journal SET actor_name = 'somebody' WHERE ENTRY"),
        of("UPDATE base_journal SET body = json_remove(body, '$.node_file') WHERE ENTRY"),
        of("UPDATE base_journal SET body = CAST(x'ff' AS TEXT) WHERE ENTRY"),
        of("UPDATE base_journal SET hash = zeroblob(32) WHERE ENTRY"),
        // The draft leads to it.
        "DELETE FROM model_draft WHERE site_revision = 2".to_owned(),
        "UPDATE model_draft SET site_revision = 9 WHERE site_revision = 2".to_owned(),
        "UPDATE model_draft SET state = 'open' WHERE site_revision = 2".to_owned(),
        "UPDATE model_draft SET state = 'open', site_revision = NULL WHERE site_revision = 2".to_owned(),
        "UPDATE model_draft SET title = 'a' || char(10) || 'b' WHERE site_revision = 2".to_owned(),
        "UPDATE model_draft SET id = 'dr_none' WHERE site_revision = 2".to_owned(),
        "UPDATE model_draft SET id = CAST(x'ff' AS TEXT) WHERE site_revision = 2".to_owned(),
        // The one of the first revision stands for this one.
        "UPDATE model_draft SET site_revision = 3 - site_revision + 9; UPDATE model_draft SET site_revision = site_revision - 9".to_owned(),
        lost(2),
    ] {
        let mut site = changed_by_the_file();
        assert_eq!(site.asks(&points(1..2)), [changed(2, File(1))]);
        site.does(&does);
        assert_eq!(site.asks(&points(1..2)), [by_nobody(2)], "{does}");
    }
}

/// Somebody who can work out the hash of an entry has written another one in its place, or one more.
#[test]
fn an_entry_that_no_publication_writes_is_nobodys() {
    let mut site = changed_by_the_file();
    let head = site.head();
    let published = site.publishes(File(1), &json!([point(1, "Fan 3")]));
    let (file, person) = (site.site.by_the_file().actor, site.site.by().actor);
    let one = Some(digest_of(1));
    let (right, stays) = (&published.revision, false);
    for (actor, node_file, revision, stays, expected) in [
        (&file, one, right, stays, changed(3, File(1))),
        (&person, None, right, stays, changed(3, Person)),
        // As it was, and once more.
        (&file, one, right, true, by_nobody(3)),
        (&person, None, right, true, by_nobody(3)),
        (&file, None, right, stays, by_nobody(3)),
        (&person, one, right, stays, by_nobody(3)),
        // The number and the digest of the revision before.
        (&file, one, &head, stays, by_nobody(3)),
        (&person, None, &head, stays, by_nobody(3)),
    ] {
        let mut site = History::on(site.site.copy());
        if !stays {
            let draft = text_id::<kelva_base::id::kind::Draft>(3);
            site.does(&format!("DELETE FROM base_journal WHERE kind = 'model.revision.published' AND subject = '{draft}'"));
        }
        let by = Publishing {
            actor: actor.clone(),
            node_file,
        };
        site.writes(&published.what, revision, &by);
        assert_eq!(
            site.asks(&points(1..2)),
            [expected],
            "{actor:?} {node_file:?}"
        );
    }
}

/// The row of the draft leads to an open one, whose only entry names the revision and is right but for that.
#[test]
fn the_entry_of_a_draft_that_was_not_published_as_the_revision_is_nobodys() {
    let mut site = History::of(&[(Person, json!([point(1, "Fan")]))]);
    let published = site.publishes(File(1), &json!([point(1, "Blower")]));
    let what = ToPublish {
        draft: site.site.open(3),
        base: published.what.base.clone(),
        changes: published.what.changes,
        rows: Vec::new(),
        sections: Vec::new(),
    };
    let by = Publishing {
        actor: site.site.by_the_file().actor,
        node_file: Some(digest_of(1)),
    };
    site.writes(&what, &published.revision, &by);
    assert_eq!(site.asks(&points(1..2)), [changed(2, File(1))]);
    by_hand(&site.site.folder, &leads_to(2, 3));
    assert_eq!(site.asks(&points(1..2)), [by_nobody(2)]);
}

/// Only the changes of a draft say what it was, and here they say something else. The sections are asked, and the entry.
#[test]
fn a_draft_whose_changes_somebody_has_altered_does_not_change_the_answer() {
    let mut site = History::of(&[
        (Person, json!([point(1, "Fan"), point(2, "Fan")])),
        (File(1), json!([point(1, "Blower")])),
        (Person, json!([point(2, "Pump")])),
        (File(2), json!([point(3, "Valve")])),
    ]);
    let expected = [changed(2, File(1)), changed(3, Person), changed(4, File(2))];
    assert_eq!(site.asks(&points(1..4)), expected);
    let of_the_third = "(SELECT id FROM model_draft WHERE site_revision = 3)";
    for does in [
        format!(
            "UPDATE model_draft_change SET key = '{}' WHERE draft = {of_the_third}",
            pt(1)
        ),
        "UPDATE model_draft_change SET after = '{\"name\":\"Fan\"}'".to_owned(),
        "DELETE FROM model_draft_change".to_owned(),
    ] {
        site.does(&does);
        assert_eq!(site.asks(&points(1..4)), expected, "{does}");
    }
}

/// What was changed after it still has its answer.
#[test]
fn nobody_can_say_what_was_before_a_revision_that_cannot_be_read() {
    let role = |right: &str| json!(["role", "operator", { "rights": [right] }]);
    let revisions = [
        (
            Person,
            json!([point(1, "Fan"), point(2, "Fan"), role("read")]),
        ),
        (File(1), json!([point(1, "Blower")])),
        (Person, json!([point(3, "Fan"), role("command")])),
        (File(2), json!([point(2, "Pump")])),
    ];
    let mut rows = points(1..4);
    rows.push(row("role", "operator"));
    let all = [
        changed(2, File(1)),
        changed(4, File(2)),
        changed(3, Person),
        changed(3, Person),
    ];
    let only = |known: [bool; 4]| {
        let answers = all.iter().zip(known);
        answers
            .map(|(it, is_known)| if is_known { *it } else { NOT_KNOWN })
            .collect::<Vec<_>>()
    };
    // The part of this point as the revision has made it. Each later one has it too, until one changes it.
    let part_of = |number: usize, point: u8, what: &str| {
        let part = PartName::of_key(&pt(point));
        format!(
            "UPDATE model_section_part SET {what} WHERE digest = (SELECT digest FROM model_revision_part \
             WHERE revision = {number} AND section = 'drivers' AND part = '{part}')"
        )
    };
    let of = |number: usize| format!("WHERE number = {number}");
    for (does, known) in [
        // The last one is held against it.
        (
            format!("UPDATE model_revision SET summary = 'x' {}", of(3)),
            [false, false, false, false],
        ),
        (
            format!("DELETE FROM model_revision {}", of(2)),
            [false, true, false, false],
        ),
        (
            format!("UPDATE model_revision SET sections = '{{}}' {}", of(1)),
            [false, true, true, true],
        ),
        // In one section, and the other one goes on.
        (
            part_of(4, 2, "document = '{}'"),
            [false, false, false, true],
        ),
        (
            part_of(1, 2, "document = replace(document, 'Fan', 'Van')"),
            [false, false, false, true],
        ),
        (
            part_of(1, 1, "document = CAST(x'ff' AS TEXT)"),
            [false, true, true, true],
        ),
        (
            part_of(1, 1, "digest = zeroblob(32)"),
            [false, true, true, true],
        ),
        // It says that it has emptied a part that nobody has ever had, so nobody can say what else it did.
        (
            "INSERT INTO model_revision_part VALUES (2, 'drivers', 'zz', NULL)".to_owned(),
            [false, true, false, false],
        ),
    ] {
        let mut site = History::of(&revisions);
        assert_eq!(site.asks(&rows), all);
        site.does(&does);
        assert_eq!(site.asks(&rows), only(known), "{does}");
    }
}

#[test]
fn a_store_that_cannot_be_read_is_an_error_and_no_answer() {
    for does in [
        "ALTER TABLE model_revision RENAME summary TO it",
        "ALTER TABLE model_section_part RENAME document TO it",
        "ALTER TABLE model_draft RENAME title TO it",
        "ALTER TABLE base_journal RENAME body TO it",
    ] {
        let mut site = changed_by_the_file();
        let head = site.head();
        site.does(does);
        let rows = points(1..2);
        let found = site
            .site
            .writer
            .read(|moment| revision::last_changes(moment, &head, &rows).map(drop));
        assert!(found.is_err(), "{does}");
    }
}

/// How many bytes the sections of these revisions have.
fn text_of(site: &mut History, section: Section, revisions: &[u64]) -> usize {
    let text = |moment: &Transaction<'_>| {
        let lengths = revisions.iter().map(|number| {
            let digests = revision::read_record(moment, *number)?.digests;
            let lists = revision::Lists::read(moment, &digests, [section])?;
            Ok::<_, Unreadable>(lists.document(moment, section)?.length())
        });
        lengths.sum::<Result<usize, _>>()
    };
    site.site.writer.read(text).unwrap()
}

/// Each section is read once for each of its digests on the way, and nothing after the last answer.
#[test]
fn it_reads_no_more_than_it_needs_and_what_is_past_the_limit_is_not_known() {
    let role = |right: &str| json!(["role", "operator", { "rights": [right] }]);
    let mut site = History::of(&[
        (
            Person,
            json!([
                point(1, "Fan"),
                point(2, "Fan"),
                point(3, "Fan"),
                role("read")
            ]),
        ),
        (File(1), json!([point(1, "Blower")])),
        (Person, json!([role("command")])),
        (Person, json!([point(3, "Valve"), role("read")])),
        (File(2), json!([point(2, "Pump")])),
    ]);
    let rows = points(1..4);
    let all = [changed(2, File(1)), changed(5, File(2)), changed(4, Person)];
    let (drivers, access) = (Section::Drivers, Section::Access);
    // The third revision has the points of the second one.
    let whole = text_of(&mut site, drivers, &[5, 4, 3, 1]);
    let two = text_of(&mut site, drivers, &[5, 4]);
    let first = Left {
        revisions: 100,
        text: 1_000_000,
    };
    let used = |left: Left| (100 - left.revisions, 1_000_000 - left.text);
    let (found, left) = site.asks_with(first, &rows);
    assert_eq!((&found[..], used(left)), (&all[..], (4, whole)));
    let (found, left) = site.asks_with(first, &rows[1..2]);
    assert_eq!((&found[..], used(left)), (&all[1..2], (1, two)));
    let of_the_role = text_of(&mut site, access, &[4, 3]);
    let (found, left) = site.asks_with(first, &[row("role", "operator")]);
    assert_eq!(
        (&found[..], used(left)),
        (&[changed(4, Person)][..], (2, of_the_role))
    );

    // Nobody has declared it, so there is no section to look into.
    let (found, left) = site.asks_with(first, &[row("grille", "x")]);
    assert_eq!((&found[..], used(left)), (&[NOT_KNOWN][..], (0, 0)));

    for (revisions, text, known) in [
        (4, whole, [true, true, true]),
        (4, whole - 1, [false, true, true]),
        (3, whole, [false, true, true]),
        (1, whole, [false, true, false]),
        (4, two, [false, true, false]),
        (4, two - 1, [false; 3]),
        (0, whole, [false; 3]),
        (4, 0, [false; 3]),
    ] {
        let (found, _) = site.asks_with(Left { revisions, text }, &rows);
        let expected = all.iter().zip(known);
        let expected = expected.map(|(it, is_known)| if is_known { *it } else { NOT_KNOWN });
        assert_eq!(found, expected.collect::<Vec<_>>(), "{revisions} {text}");
    }
}

/// No node publishes one that is heavier than a head may be. Somebody can have written it by hand, and a start would take
/// all the memory for it.
#[test]
fn a_section_that_is_too_heavy_is_not_looked_into() {
    let mut site = changed_by_the_file();
    let (head, rows) = (site.head(), points(1..2));
    let weight = |moment: &Transaction<'_>| {
        let lists = revision::Lists::read(moment, &head, [Section::Drivers])?;
        Ok::<_, Unreadable>(lists.document(moment, Section::Drivers)?.weight())
    };
    let weight = site.site.writer.read(weight).unwrap();
    for (heaviest_head, expected) in [(weight, changed(2, File(1))), (weight - 1, NOT_KNOWN)] {
        let rules = Rules {
            heaviest_head,
            ..RULES
        };
        let ask = |moment: &Transaction<'_>| {
            let found = last_changes_by(&rules, &mut { Left::AT_FIRST }, moment, &head, &rows)?;
            Ok::<_, StoreError>(found[&rows[0]])
        };
        assert_eq!(site.site.writer.read(ask), Ok(expected), "{heaviest_head}");
    }
}

/// Which row, and what it is to say. The last of the values takes it away.
type Edit = (usize, usize);

const ROWS: usize = 6;

/// What makes the next revision, when it changes anything.
#[derive(Clone, Debug)]
enum Act {
    Edits(Vec<Edit>),
    /// Rolls back from one of the revisions to another one, in either order.
    RollsBack([prop::sample::Index; 2]),
}

fn row_of(number: usize) -> RowId {
    match number {
        0..3 => row("point", &pt(number as u8)),
        3 => row("device", &text_id::<kelva_base::id::kind::Device>(1)),
        4 => row("role", "operator"),
        _ => row("role", "guest"),
    }
}

/// How often each of these came out.
#[derive(Default)]
struct Ends {
    of_the_file: Cell<u32>,
    of_a_person: Cell<u32>,
    gone: Cell<u32>,
    never_there: Cell<u32>,
    without_an_entry: Cell<u32>,
    rolled_back: Cell<u32>,
}

/// Held against every revision, read one by one, and against who has published it.
#[test]
fn the_last_change_is_the_one_that_a_walk_through_every_revision_finds() {
    let config = ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let by = prop_oneof![Just(Person), (1..4_u8).prop_map(File)];
    let edits = prop::collection::vec((0..ROWS, 0..3_usize), 1..5);
    let act = prop_oneof![
        2 => edits.prop_map(Act::Edits),
        1 => any::<[prop::sample::Index; 2]>().prop_map(Act::RollsBack),
    ];
    let acts = prop::collection::vec((by, act), 1..12);
    // The revision that has lost its entry.
    let lost = prop::option::of(any::<prop::sample::Index>());
    let ends = Ends::default();
    let run =
        TestRunner::new(config).run(&(acts, lost), |(acts, lost)| one_run(&acts, lost, &ends));
    run.unwrap();
    // So that this does not go quiet one day.
    let Ends {
        of_the_file,
        of_a_person,
        gone,
        never_there,
        without_an_entry,
        rolled_back,
    } = &ends;
    let found = [
        of_the_file,
        of_a_person,
        gone,
        never_there,
        without_an_entry,
        rolled_back,
    ]
    .map(Cell::get);
    assert!(found.iter().all(|count| *count > 0), "{found:?}");
}

fn one_run(
    acts: &[(By, Act)],
    lost: Option<prop::sample::Index>,
    ends: &Ends,
) -> Result<(), TestCaseError> {
    let count = |cell: &Cell<u32>, is_so: bool| cell.set(cell.get() + u32::from(is_so));
    let mut site = History::of(&[]);
    // What each revision has, the one before the first too, and who has published it.
    let mut states = vec![vec![None; ROWS]];
    let mut authors = Vec::new();
    let mut rollbacks = Vec::new();
    for (by, act) in acts {
        let was = states.last().unwrap();
        let mut then = was.clone();
        let mut back = None;
        match act {
            Act::Edits(edits) => {
                for (row, says) in edits {
                    then[*row] = Some(*says).filter(|says| *says < 2);
                }
            }
            Act::RollsBack(_) if authors.is_empty() => continue,
            Act::RollsBack(range) => {
                let mut range = range.map(|it| it.index(authors.len()) + 1);
                range.sort_unstable();
                let (before, after) = (&states[range[0] - 1], &states[range[1]]);
                // A row that was changed since stays.
                for row in (0..ROWS).filter(|it| was[*it] == after[*it]) {
                    then[row] = before[row];
                }
                back = Some(range);
            }
        }
        if then == *was {
            continue;
        }
        // Only a person takes something back.
        let by = if back.is_some() { Person } else { *by };
        if let Some(range) = back {
            site.rolls_back(range);
        } else {
            let (right, name) = (["read", "command"], ["Fan", "Pump"]);
            let changes = (0..ROWS).filter(|it| then[*it] != was[*it]).map(|number| {
                let RowId { record, key } = row_of(number);
                let after = then[number].map(|says| match &*record {
                    "role" => json!({ "rights": [(right[says])] }),
                    _ => json!({ "name": (name[says]) }),
                });
                json!([record, key, after])
            });
            site.publishes(by, &changes.collect());
        }
        authors.push(by);
        rollbacks.push(back.is_some());
        states.push(then);
    }
    if authors.is_empty() {
        return Ok(());
    }
    let lost = lost.map(|lost| lost.index(authors.len()) + 1);
    if let Some(lost) = lost {
        let of = format!("(SELECT id FROM model_draft WHERE site_revision = {lost})");
        site.does(&format!(
            "DELETE FROM base_journal WHERE kind = 'model.revision.published' AND subject = {of}"
        ));
    }
    // One of them twice.
    let rows: Vec<_> = (0..=ROWS).map(|it| row_of(it % ROWS)).collect();
    let head = authors.len();
    for (number, found) in site.asks(&rows).into_iter().enumerate() {
        let number = number % ROWS;
        let at = |revision: usize| &states[revision][number];
        let last = (1..=head).rev().find(|it| at(*it) != at(it - 1));
        let expected = match last {
            None => NOT_KNOWN,
            Some(last) if lost == Some(last) => by_nobody(last as u64),
            Some(last) => changed(last as u64, authors[last - 1]),
        };
        prop_assert_eq!(found, expected, "{}", rows[number]);
        count(&ends.never_there, last.is_none());
        count(&ends.gone, last.is_some() && at(head).is_none());
        count(&ends.without_an_entry, last.is_some() && lost == last);
        let is_the_file = matches!(found.by, ChangedBy::NodeFile(_));
        let is_a_person = found.by == ChangedBy::SomebodyElse;
        count(&ends.of_the_file, is_the_file);
        count(&ends.of_a_person, is_a_person);
        let is_back = last.is_some_and(|last| rollbacks[last - 1]);
        count(&ends.rolled_back, is_back && is_a_person);
    }
    Ok(())
}
