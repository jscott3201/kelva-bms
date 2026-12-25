//! What a start does with the drafts that the node file has left: all of them go, and nobody else's.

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
    fn opens(&mut self, number: u8, by: &By) -> DraftRef {
        let step = open(id(number), NAME, by).unwrap();
        self.store(&step).unwrap()
    }

    /// What every start does first with the drafts.
    pub(crate) fn discard_all_of_the_file(
        &mut self,
    ) -> Result<AllDiscarded, ChangeError<DraftRefused>> {
        let by = self.by_the_file();
        self.writer
            .change(|change| discard_all_of(change, id(7), &by))
    }
}

const fn all(discarded: usize, altered: usize) -> AllDiscarded {
    AllDiscarded { discarded, altered }
}

#[test]
fn every_open_draft_of_the_node_file_is_discarded_and_none_of_anybody_else() {
    let mut site = Site::new();
    let file = site.by_the_file();
    // One that is whole, one with nothing in it, and one with each mark.
    let whole = site.opens(1, &file);
    site.add(whole, &[point("pt_1", Some(&named("Blower")))]);
    site.opens(2, &file);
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
    let person = Who::Person {
        id: id(7),
        name: name(),
    };
    let others = [
        site.by(),
        site.by_other(person),
        site.by_other(Who::PersonAsNamed(name())),
        site.by_service(NodeService::NodeFile, 8),
        site.by_service(NodeService::Node, 9),
    ];
    for (number, by) in (10..).zip(&others) {
        site.opens(number, by);
        let _theirs = site.opens_marked(number + 10, of_the_file(2), by).unwrap();
    }

    let read = |site: &mut Site| {
        let numbers = (1..7).chain(10..15).chain(20..25);
        let drafts = numbers.map(|number| (number, site.read(id(number)).unwrap()));
        drafts.collect::<Vec<_>>()
    };
    let (before, entries) = (read(&mut site), site.entries().len());
    site.clock.advance(Duration::from_secs(1));
    let discarded = Some((file.actor.words(), site.clock.clock().now().civil()));
    assert_eq!(site.discard_all_of_the_file(), Ok(all(4, 0)));
    for ((number, before), (_, after)) in before.into_iter().zip(read(&mut site)) {
        let expected = if number < 5 {
            let at = DraftRef {
                revision: before.at.revision + 1,
                ..before.at
            };
            Draft {
                at,
                state: State::Discarded,
                discarded: discarded.clone(),
                ..before
            }
        } else {
            before
        };
        assert_eq!(after, expected, "{number}");
    }
    let entries = site.entries().split_off(entries).into_iter();
    let entries = entries.map(|(kind, subject, _)| (kind, subject));
    let expected = [1, 2, 3, 4].map(|number| {
        let draft: DraftId = id(number);
        ("model.draft.discarded".to_owned(), draft.to_string())
    });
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
    by_hand(
        &site.folder,
        "CREATE TRIGGER refuses AFTER INSERT ON base_journal WHEN NEW.sequence = 6 \
         BEGIN SELECT RAISE(ABORT, 'no'); END",
    );
    assert!(site.discard_all_of_the_file().is_err());
    assert_eq!(site.everything(), before);
    by_hand(&site.folder, "DROP TRIGGER refuses");
    assert_eq!(site.discard_all_of_the_file(), Ok(all(3, 0)));
}

/// It would be so at every start from then on. Nobody can publish such a draft either.
#[test]
fn a_draft_that_is_altered_stays_and_keeps_no_other_one_from_being_discarded() {
    let long = format!("author = '{}'", "A".repeat(2_000));
    for (sets, altered) in [
        ("title = ''", 1),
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
        let which: DraftId = id(2);
        let does = format!(
            "PRAGMA ignore_check_constraints = ON; UPDATE model_draft SET {sets} WHERE id = '{which}'"
        );
        by_hand(&site.folder, &does);
        let found = site.discard_all_of_the_file();
        assert_eq!(found, Ok(all(2, altered)), "{sets}");
        for number in [1, 3] {
            let state = site.read(id(number)).unwrap().state;
            assert_eq!(state, State::Discarded, "{sets}");
        }
        assert!(site.read(id(2)).is_err(), "{sets}");
        let entries = site.entries();
        assert_eq!(entries.len(), 5, "{sets}");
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
    let found = site.discard_all_of_the_file();
    assert_eq!(found, Ok(all(MOST_OPEN_OF_A_SERVICE, 0)));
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
