//! A draft that takes more than one call: nobody takes a part of it for the whole, whatever happens in between.

mod killed;
mod measured;
mod stored;

use std::ops::Range;

use super::*;
use crate::draft::filling::{Filled, FilledBy, Filler, Filling, NotFilled};
use crate::plan::tests::{ALL, pt};

/// The mark of a draft that has so many changes when it is whole.
pub(crate) const fn marked(changes: usize) -> Filling {
    let by = FilledBy::Rollback { first: 2, last: 4 };
    Filling { by, changes }
}

impl Site {
    /// Opens the draft number `number`, which has so many changes when it is whole, as somebody who has read the present
    /// head.
    pub(crate) fn opens_to_fill(
        &mut self,
        number: u8,
        changes: usize,
    ) -> Result<Filler, NotFilled> {
        let by = self.by();
        self.opens_marked(number, marked(changes), &by)
    }

    /// The same with this mark, as this one.
    pub(crate) fn opens_marked(
        &mut self,
        number: u8,
        mark: Filling,
        by: &By,
    ) -> Result<Filler, NotFilled> {
        let head = self.writer.read(revision::head_record).unwrap();
        let read_in = head.map(|head| head.digests.revision());
        let filler = Filler::open(&mut self.writer, id(number), "Roll back", mark, read_in, by);
        filler.map(|it| Filler {
            declared: ALL,
            ..it
        })
    }

    /// One call, with a new point for each of these numbers.
    pub(crate) fn fills(&mut self, filler: Filler, points: Range<u8>) -> Result<Filled, NotFilled> {
        let rows = new_points(points);
        self.fills_with(filler, &changes_of_points(&rows))
    }

    fn fills_with(
        &mut self,
        filler: Filler,
        changes: &[RowChange<'_>],
    ) -> Result<Filled, NotFilled> {
        let by = self.by();
        filler.add(&mut self.writer, changes, Source::Node, &by)
    }

    /// A call that is stored although nobody knows it, and what the filler makes of that.
    pub(crate) fn fills_unknown(
        &mut self,
        filler: &Filler,
        points: Range<u8>,
    ) -> Result<Filled, NotFilled> {
        let stored = self.fills_in_parts(filler, points, |_| ());
        let why = stored.map_or_else(|why| why, |_| ChangeError::NotKnown(StoreError::Full));
        let by = self.by();
        filler.after(&mut self.writer, why, &by).map(Filled::Whole)
    }

    /// The two parts of a call, with something in between. Gives the draft as it is then, and whether it is whole.
    fn fills_in_parts(
        &mut self,
        filler: &Filler,
        points: Range<u8>,
        between: impl FnOnce(&Folder),
    ) -> Result<(DraftRef, bool), ChangeError<DraftRefused>> {
        let (by, rows) = (self.by(), new_points(points));
        let (changes, writer) = (changes_of_points(&rows), &mut self.writer);
        let step = writer.read(|moment| filler.prepared(moment, &changes, Source::Node, &by));
        let step = step.map_err(ChangeError::NotStored)?;
        between(&self.folder);
        writer.change(|change| filler.stored(change, &step))
    }

    /// Takes the mark away in the file.
    fn unmark(&self) {
        let none =
            "filling = NULL, filling_first = NULL, filling_last = NULL, filling_changes = NULL";
        by_hand(&self.folder, &format!("UPDATE model_draft SET {none}"));
    }

    /// How many changes the draft has, and its state and mark.
    fn filled(&mut self, number: u8) -> (usize, State, Option<Filling>) {
        let draft = self.read(id(number)).unwrap();
        (self.changes(id(number)).len(), draft.state, draft.filling)
    }
}

/// The key and the row of each of these points.
fn new_points(points: Range<u8>) -> Vec<(String, Fields)> {
    let row = |number| (pt(number), named(&format!("Fan {number}")));
    points.map(row).collect()
}

fn changes_of_points(rows: &[(String, Fields)]) -> Vec<RowChange<'_>> {
    let changes = rows.iter().map(|(key, row)| point(key, Some(row)));
    changes.collect()
}

pub(crate) fn partly(filled: Result<Filled, NotFilled>) -> Filler {
    match filled {
        Ok(Filled::Partly(filler)) => filler,
        other => panic!("{other:?}"),
    }
}

fn whole(filled: Result<Filled, NotFilled>) -> DraftRef {
    match filled {
        Ok(Filled::Whole(draft)) => draft,
        other => panic!("{other:?}"),
    }
}

fn not_filled<T: Debug>(result: Result<T, NotFilled>) -> NotFilled {
    result.unwrap_err()
}

/// Of which nothing is stored, and after which no open draft is left.
fn cleaned_up(why: DraftRefused) -> NotFilled {
    NotFilled {
        why: ChangeError::NotStored(why),
        left: None,
    }
}

const OPEN: State = State::Open;

#[test]
fn a_draft_has_its_mark_until_its_last_call_and_is_like_any_other_then() {
    let mut site = Site::new();
    let mut filler = site.opens_to_fill(1, 5).unwrap();
    assert_eq!(site.filled(1), (0, OPEN, Some(marked(5))));
    for (points, here) in [(1..3, 2), (3..5, 4)] {
        filler = partly(site.fills(filler, points));
        assert_eq!(site.filled(1), (here, OPEN, Some(marked(5))));
    }
    let draft = whole(site.fills(filler, 5..6));
    assert_eq!(site.filled(1), (5, OPEN, None));

    // One that somebody fills by hand with the same rows.
    let mut other = site.open(2);
    for points in [1..3, 3..5, 5..6] {
        let rows = new_points(points);
        let (by, changes) = (site.by(), changes_of_points(&rows));
        let step = site
            .writer
            .read(|moment| add_of(ALL, moment, other, Some(1), &changes, Source::Node, &by));
        other = site.store(&step.unwrap()).unwrap();
    }
    assert_eq!(site.changes(id(1)), site.changes(id(2)));
    assert_eq!(draft.revision, other.revision);

    // Everybody can edit it from here on, and it can become a site revision.
    let draft = site.take_back(draft, 5);
    let blower = named("Blower");
    let draft = site.add(draft, &[point("pt_1", Some(&blower))]);
    let done = site.writer.change(|change| publish_as(change, draft));
    assert!(done.is_ok());
    assert_eq!(site.filled(1), (6, State::Published(2), None));
}

/// Whatever revision of the draft they have seen, and also before its first call.
#[test]
fn nobody_else_changes_a_draft_that_is_being_filled_and_everybody_can_discard_it() {
    for calls in 0..2 {
        let mut site = Site::new();
        let mut filler = site.opens_to_fill(1, 3).unwrap();
        if calls == 1 {
            filler = partly(site.fills(filler, 1..3));
        }
        let before = site.everything();
        let blower = named("Blower");
        for revision in [0, 1, 2, u64::MAX] {
            let seen = DraftRef {
                id: id(1),
                revision,
            };
            let refusal = DraftRefused::BeingFilled(marked(3));
            let add = site.prepared(seen, &[point("pt_2", Some(&blower))]);
            assert_eq!(unprepared(add), refusal);
            assert_eq!(unprepared(site.taking_back(seen, 1)), refusal);
        }
        // Not even as the head that there is.
        let at = site.read(id(1)).unwrap().at;
        let done = site.writer.change(|change| publish_as(change, at));
        assert!(matches!(refused(done), DraftRefused::Store(_)));
        assert_eq!(site.everything(), before);

        site.discard(at);
        // It says that it never was whole.
        let expected = (calls * 2, State::Discarded, Some(marked(3)));
        assert_eq!(site.filled(1), expected);
        // Whoever fills it hears of that, and has nothing to clean up.
        let before = site.everything();
        let gone = DraftRefused::NotOpen(State::Discarded);
        assert_eq!(not_filled(site.fills(filler, 3..4)), cleaned_up(gone));
        assert_eq!(site.everything(), before);
    }
}

/// What came before it stays readable, and the journal has an entry of the opening and one of the end.
#[test]
fn a_call_that_is_refused_leaves_no_open_draft() {
    let nothing = |at| DraftRefused::Change {
        at,
        why: NotAChange::Nothing,
    };
    let row = RowId {
        record: "point".to_owned(),
        key: "pt_2".to_owned(),
    };
    let moved = NotAChange::RowMoved { row, head: 2 };
    let fan = NotAChange::NoSuchRecord("fan".to_owned());
    let (blower, pump) = (named("Blower"), named("Pump"));
    let of_no_record = RowChange {
        record: "fan",
        ..point("pt_9", Some(&blower))
    };
    let good = || point("pt_8", Some(&blower));
    for (changes, why) in [
        (vec![], nothing(0)),
        // The head has it so already.
        (vec![good(), point("pt_1", Some(&named("Fan")))], nothing(1)),
        (
            vec![good(), of_no_record],
            DraftRefused::Change { at: 1, why: fan },
        ),
        // Somebody else has published it anew since the draft was opened.
        (
            vec![point("pt_2", Some(&pump))],
            DraftRefused::Change { at: 0, why: moved },
        ),
        (
            vec![good(); MOST_IN_A_CALL + 1],
            DraftRefused::TooMuch(Bound::ChangesInACall),
        ),
        (
            vec![good(), point("pt_9", None), point("pt_1", None)],
            DraftRefused::Change {
                at: 1,
                why: NotAChange::Nothing,
            },
        ),
        (
            vec![good(), point("pt_1", None)],
            DraftRefused::MoreThanSaid {
                would_be: 4,
                said: 3,
            },
        ),
    ] {
        let mut site = Site::new();
        let filler = site.opens_to_fill(1, 3).unwrap();
        let filler = partly(site.fills(filler, 1..3));
        site.publish(&[("pt_1", "Fan"), ("pt_2", "Second pump")]);
        let refused = not_filled(site.fills_with(filler, &changes));
        assert_eq!(refused, cleaned_up(why));
        assert_eq!(site.filled(1), (2, State::Discarded, Some(marked(3))));
        let entries = site.entries().into_iter().map(|it| it.0);
        let expected = ["model.draft.opened", "model.draft.discarded"];
        assert_eq!(entries.collect::<Vec<_>>(), expected);
    }
}

/// Whoever has brought all that they have still has the filler then, and nothing takes the mark away.
#[test]
fn a_draft_with_fewer_changes_than_were_said_is_given_up() {
    let mut site = Site::new();
    let filler = site.opens_to_fill(1, 3).unwrap();
    let filler = partly(site.fills(filler, 1..3));
    let by = site.by();
    assert_eq!(filler.give_up(&mut site.writer, &by), Ok(()));
    assert_eq!(site.filled(1), (2, State::Discarded, Some(marked(3))));

    // It is no error when somebody else was first.
    let filler = site.opens_to_fill(2, 3).unwrap();
    let at = site.read(id(2)).unwrap().at;
    site.discard(at);
    let before = site.everything();
    assert_eq!(filler.give_up(&mut site.writer, &by), Ok(()));
    assert_eq!(site.everything(), before);
}

#[test]
fn a_draft_that_cannot_be_opened_to_be_filled_leaves_nothing_and_no_other_draft_is_touched() {
    let mut site = Site::new();
    let theirs = site.opens_to_fill(1, 3).unwrap();
    let before = site.everything();
    let taken = DraftRefused::IdTaken(id(1));
    assert_eq!(not_filled(site.opens_to_fill(1, 3)), cleaned_up(taken));
    let (at, why) = (0, NotAChange::Nothing);
    let nothing = DraftRefused::Change { at, why };
    assert_eq!(not_filled(site.opens_to_fill(2, 0)), cleaned_up(nothing));
    let too_much = DraftRefused::TooMuch(Bound::ChangesInADraft);
    let more = site.opens_to_fill(2, MOST_IN_A_DRAFT + 1);
    assert_eq!(not_filled(more), cleaned_up(too_much));
    let by = site.by();
    let mark = marked(3);
    let no_line = Filler::open(&mut site.writer, id(2), "a\nb", mark, None, &by);
    assert_eq!(not_filled(no_line), cleaned_up(DraftRefused::Title));
    // The numbers of the revisions go the wrong way round, or are none.
    for (first, last) in [(4, 2), (0, 0), (0, 2), (1, u64::MAX)] {
        let by_none = FilledBy::Rollback { first, last };
        let mark = Filling {
            by: by_none,
            ..mark
        };
        let refused = Filler::open(&mut site.writer, id(2), "Roll back", mark, None, &by);
        let why = DraftRefused::NotInOrder { first, last };
        assert_eq!(not_filled(refused), cleaned_up(why));
    }
    assert_eq!(site.everything(), before);
    // The other one goes on.
    whole(site.fills(theirs, 1..4));
}

/// The number that the file says is not taken for what the filler has said, and neither is a mark that is gone.
#[test]
fn a_mark_that_somebody_alters_while_the_draft_is_filled_makes_no_part_the_whole() {
    for changes in [Some(2), Some(3), None] {
        let mut site = Site::new();
        let filler = site.opens_to_fill(1, 4).unwrap();
        let filler = partly(site.fills(filler, 1..3));
        match changes {
            Some(changes) => {
                let sql = format!("UPDATE model_draft SET filling_changes = {changes}");
                by_hand(&site.folder, &sql);
            }
            None => site.unmark(),
        }
        let refused = not_filled(site.fills(filler, 3..4));
        assert_eq!(refused, cleaned_up(DraftRefused::Altered("filling")));
        let (here, state, _) = site.filled(1);
        assert_eq!((here, state), (2, State::Discarded), "{changes:?}");
    }
}

/// Somebody has taken the mark away in the file and brought the rest by hand. The call is refused, so it is no success that
/// the draft has as many changes as it was to have.
#[test]
fn a_call_that_is_refused_never_counts_as_the_last_one() {
    let mut site = Site::new();
    let filler = site.opens_to_fill(1, 3).unwrap();
    let filler = partly(site.fills(filler, 1..3));
    site.unmark();
    let at = site.read(id(1)).unwrap().at;
    let blower = named("Blower");
    site.add(at, &[point("pt_1", Some(&blower))]);
    let refused = not_filled(site.fills(filler, 3..4));
    assert_eq!(refused, cleaned_up(DraftRefused::Altered("filling")));
    assert_eq!(site.filled(1), (3, State::Discarded, None));
}

#[test]
fn whoever_reads_that_a_draft_is_not_filled_is_told_which_one_is_left() {
    let of_nobody = |left| NotFilled {
        why: ChangeError::NotKnown(StoreError::Full),
        left,
    };
    let start = "the draft is not filled: nobody knows whether it is stored: the disk with the node store is full";
    assert_eq!(of_nobody(None).to_string(), start);
    let draft: DraftId = id(1);
    let expected = format!(
        "{start}. The draft {draft} may be left, so look at it: when it is open and is not being filled any more it is \
         whole, and when it is still being filled it can only be discarded"
    );
    assert_eq!(of_nobody(Some(draft)).to_string(), expected);
    let one = FilledBy::Rollback { first: 3, last: 3 };
    assert_eq!(one.to_string(), "a rollback of the site revision 3");
}
