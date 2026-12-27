//! What a start does with the drafts that the node file has left: all of them go, and nobody else's.

use std::fs;

use kelva_base::journal::NodeService;

use super::filling::marked;
use super::*;
use crate::draft::filling::{FilledBy, Filling};

/// The mark of a draft that the node file fills.
pub(crate) const fn of_the_file(changes: usize) -> Filling {
    let by = FilledBy::NodeFile;
    Filling { by, changes }
}

const NAME: &str = NodeService::NodeFile.name();

impl Site {
    /// This part of the node, with the id number `number`, now.
    pub(crate) fn by_service(&self, service: NodeService, number: u8) -> By {
        let id = id(number);
        self.by_other(Who::Service { service, id })
    }

    /// The node file of this site.
    pub(crate) fn by_the_file(&self) -> By {
        self.by_service(NodeService::NodeFile, 7)
    }

    fn by_other(&self, who: Who) -> By {
        By {
            actor: who.into(),
            ..self.by()
        }
    }

    /// Opens the draft number `number`, with what a start would call it.
    pub(crate) fn opens(&mut self, number: u8, by: &By) -> DraftRef {
        let step = open(id(number), NAME, by).unwrap();
        self.store(&step).unwrap()
    }

    /// What every start does first with the drafts.
    pub(crate) fn discard_all_of_the_file(
        &mut self,
    ) -> Result<AllDiscarded, ChangeError<DraftRefused>> {
        let by = self.by_the_file();
        self.writer
            .change(|change| discard_all_of(change, NodeService::NodeFile, &by))
    }
}

const fn all(discarded: usize, altered: usize) -> AllDiscarded {
    AllDiscarded { discarded, altered }
}

#[test]
fn every_open_draft_of_the_node_file_is_discarded_and_none_of_anybody_else() {
    let mut site = Site::new();
    let file = site.by_the_file();
    // One that is whole, one of the time when the file had another id, and one with each mark.
    let whole = site.opens(1, &file);
    site.add(whole, &[point("pt_1", Some(&named("Blower")))]);
    let before = site.by_service(NodeService::NodeFile, 8);
    site.opens(2, &before);
    for (number, mark) in [(3, of_the_file(2)), (4, marked(2))] {
        let _left = site.opens_marked(number, mark, &file).unwrap();
    }
    // What is over stays so.
    let over = site.opens(5, &file);
    site.discard(over);
    let over = site.opens(6, &file);
    let published = site.writer.change(|change| publish_as(change, over));
    assert!(published.is_ok());
    // All of these look like the node file, and none is.
    let name = || Name::new(NAME).unwrap();
    let person = |id, name| Who::Person { id, name };
    let others = [
        site.by(),
        site.by_other(person(id(7), name())),
        site.by_other(Who::PersonAsNamed(name())),
        site.by_service(NodeService::Node, 7),
    ];
    for (number, by) in (10..).zip(&others) {
        site.opens(number, by);
        let _theirs = site.opens_marked(number + 10, of_the_file(2), by).unwrap();
    }

    let read = |site: &mut Site| {
        let numbers = (1..7).chain(10..14).chain(20..24);
        let drafts = numbers.map(|number| (number, site.read(id(number)).unwrap()));
        drafts.collect::<Vec<_>>()
    };
    let (before, entries) = (read(&mut site), site.entries().len());
    site.clock.advance(Duration::from_secs(1));
    let discarded = Some((file.actor.words(), site.clock.clock().now().civil()));
    assert_eq!(site.discard_all_of_the_file(), Ok(all(4, 0)));
    for ((number, mut expected), (_, after)) in before.into_iter().zip(read(&mut site)) {
        if number < 5 {
            expected.at.revision += 1;
            expected.state = State::Discarded;
            expected.discarded = discarded.clone();
        }
        assert_eq!(after, expected, "{number}");
    }
    let entries = site.entries().split_off(entries).into_iter();
    let entries = entries.map(|(kind, subject, _)| (kind, subject));
    let ids = [1, 2, 3, 4].map(text_id::<kind::Draft>);
    let expected = ids.map(|draft| ("model.draft.discarded".to_owned(), draft));
    assert_eq!(entries.collect::<Vec<_>>(), expected);

    // The start after that finds nothing to do.
    let before = site.everything();
    assert_eq!(site.discard_all_of_the_file(), Ok(all(0, 0)));
    assert_eq!(site.everything(), before);
}

#[test]
fn the_drafts_of_the_node_file_are_discarded_together_or_not_at_all() {
    let mut site = Site::new();
    let file = site.by_the_file();
    for number in 1..4 {
        site.opens(number, &file);
    }
    let before = site.everything();
    // The entry of the third one.
    let refuses = "CREATE TRIGGER refuses AFTER INSERT ON base_journal WHEN NEW.sequence = 6 \
                   BEGIN SELECT RAISE(ABORT, 'no'); END";
    by_hand(&site.folder, refuses);
    assert!(site.discard_all_of_the_file().is_err());
    assert_eq!(site.everything(), before);
    by_hand(&site.folder, "DROP TRIGGER refuses");
    assert_eq!(site.discard_all_of_the_file(), Ok(all(3, 0)));
}

/// It would be so at every start from then on. Nobody can publish such a draft either.
#[test]
fn a_draft_that_is_altered_stays_and_keeps_no_other_one_from_being_discarded() {
    let long = format!("author = '{}'", "A".repeat(2_000));
    let [that_of_the_person, that_of_none] =
        [4, 9].map(|number| format!("id = '{}'", text_id::<kind::Draft>(number)));
    for (sets, altered) in [
        ("title = ''", 1),
        ("title = NULL", 1),
        ("revision = 9223372036854775807", 1),
        (&*that_of_the_person, 1),
        (&*that_of_none, 1),
        ("filling = 'rollback'", 1),
        ("filling_first = 1, filling_last = 1", 1),
        ("filling_changes = 0", 1),
        ("id = 'dr_1'", 1),
        ("id = CAST(x'ff' AS TEXT)", 1),
        // Nobody can say whose these are.
        ("author = '{}'", 0),
        ("author = replace(author, 'Node file', 'Another')", 0),
        ("author = CAST(x'ff' AS TEXT)", 0),
        (&*long, 0),
        ("state = 'half open'", 0),
    ] {
        let mut site = Site::new();
        let file = site.by_the_file();
        for number in 1..4 {
            let _left = site.opens_marked(number, of_the_file(2), &file).unwrap();
        }
        site.open(4);
        let does = format!("UPDATE model_draft SET {sets} WHERE rowid = 2");
        by_hand(&site.folder, &damage(&does));
        let before = site.everything();
        let found = site.discard_all_of_the_file().unwrap();
        assert_eq!(found, all(2, altered), "{sets}");
        assert!(site.read(id(2)).is_err(), "{sets}");
        assert_eq!(site.entries().len(), 6, "{sets}");
        // Nothing is written of the altered one, and nothing of the person's.
        let (after, two) = (site.everything(), [1, 3].map(text_id::<kind::Draft>));
        let mut changed = before.iter().filter(|row| !after.contains(row));
        assert!(two.iter().all(|id| changed.next().unwrap().contains(id)));
        assert_eq!(changed.next(), None, "{sets}");
    }
}

/// No draft is altered here. The first index has only lost one, and what cannot be read after that is not the draft's fault.
#[test]
fn a_store_that_nobody_can_read_is_no_altered_draft() {
    let mut site = Site::new();
    let file = site.by_the_file();
    site.opens(1, &file);
    let to_5 = "PRAGMA ignore_check_constraints = ON; UPDATE model_draft SET site_revision = 5";
    by_hand(&site.folder, to_5);
    let to_null = damage("UPDATE model_draft SET site_revision = NULL");
    by_hand(&site.folder, &to_null);
    let folder = site.folder.as_after_a_kill(0);
    assert_eq!(site.discard_all_of_the_file(), Ok(all(1, 0)));

    // Only the reader of a draft asks for its title.
    site.opens(2, &file);
    by_hand(&site.folder, "ALTER TABLE model_draft RENAME title TO it");
    let no_title = refused(site.discard_all_of_the_file());
    let page = "SELECT 4096 * (rootpage - 1) FROM sqlite_schema WHERE name = 'model_draft_by_id'";
    let other = Connection::open(folder.file()).unwrap();
    let page: u32 = other.query_row(page, [], |row| row.get(0)).unwrap();
    let mut store = fs::read(folder.file()).unwrap();
    store[page as usize..][..4096].fill(0xEE);
    fs::write(folder.file(), store).unwrap();
    let no_page = refused(site.on(folder).discard_all_of_the_file());
    for why in [no_title, no_page] {
        assert!(matches!(why, DraftRefused::Store(_)), "{why:?}");
    }
}

/// Only somebody who writes into the file makes so many.
#[test]
fn more_drafts_of_the_node_file_than_any_start_leaves_are_refused_and_all_stay() {
    let mut site = Site::new();
    let (file, person) = (site.by_the_file(), site.by());
    let most = u8::try_from(MOST_OPEN_OF_A_SERVICE).unwrap();
    // Those of others do not count.
    site.opens(0, &person);
    for number in 1..=most {
        site.opens(number, &file);
    }
    let found = site.discard_all_of_the_file().unwrap();
    assert_eq!(found, all(MOST_OPEN_OF_A_SERVICE, 0));
    for number in 0..=most {
        site.opens(number + most + 1, &file);
    }
    let before = site.everything();
    let why = DraftRefused::TooMuch(Bound::OpenOfAService);
    let says = "there are at most 100 open drafts of one part of the node";
    assert_eq!(why.to_string(), says);
    assert_eq!(refused(site.discard_all_of_the_file()), why);
    assert_eq!(site.everything(), before);
}
