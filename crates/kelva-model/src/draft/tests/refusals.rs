//! What somebody reads when a step is refused, and what goes into the log.

use kelva_base::journal::{NotAnEntry, NotAppended};

use super::*;
use crate::record::FieldRefused;
use crate::revision::Unreadable;

/// Every refusal, with its words.
#[test]
fn a_refusal_says_what_is_wrong_and_what_there_may_be() {
    let change = |why| DraftRefused::Change { at: 2, why };
    let row = RowId {
        record: "role".to_owned(),
        key: "operator".to_owned(),
    };
    let form = canonical::Refused {
        reason: Reason::Null,
        at: None,
    };
    let field = FieldRefused::Operated {
        record: "point",
        field: "held_value",
    };
    let draft: DraftId = id(1);
    let says = [
        (
            DraftRefused::Store(StoreError::Full),
            "the disk with the node store is full".to_owned(),
        ),
        (
            DraftRefused::Journal(NotAppended::Store(StoreError::Busy)),
            "another connection keeps the node store busy".to_owned(),
        ),
        (
            DraftRefused::Entry(NotAnEntry::NoJson("model.draft.opened")),
            NotAnEntry::NoJson("model.draft.opened").to_string(),
        ),
        (
            DraftRefused::Revision(Unreadable::NeverPublished(7)),
            "there is no site revision 7".to_owned(),
        ),
        (
            DraftRefused::Altered("title"),
            "the draft is not as the node has stored it: title is altered".to_owned(),
        ),
        (
            DraftRefused::Altered("the number of the changes"),
            "the draft is not as the node has stored it: the number of the changes is altered".to_owned(),
        ),
        (
            DraftRefused::NoSuchDraft(draft),
            format!("there is no draft {draft}"),
        ),
        (
            DraftRefused::IdTaken(draft),
            format!("there is a draft {draft} already"),
        ),
        (
            DraftRefused::NotOpen(State::Published(4)),
            "the draft is published, as the site revision 4".to_owned(),
        ),
        (
            DraftRefused::NotOpen(State::Discarded),
            "the draft is discarded".to_owned(),
        ),
        (
            DraftRefused::Moved {
                given: 1,
                present: 2,
            },
            "the draft was changed: this is for its revision 1, and it has the revision 2".to_owned(),
        ),
        (
            DraftRefused::BeingFilled(super::filling::marked(7)),
            "the draft is still being filled by a rollback of the site revisions 2 to 4: nobody else changes it before \
             it is whole, but it can be discarded"
                .to_owned(),
        ),
        (
            DraftRefused::NotInOrder { first: 4, last: 2 },
            "there are no site revisions 4 to 2 that could be rolled back".to_owned(),
        ),
        (
            DraftRefused::MoreThanSaid {
                would_be: 8,
                said: 7,
            },
            "the draft was to have 7 changes when it is whole, and would have 8".to_owned(),
        ),
        (
            DraftRefused::NotTheHead(3),
            "the site revision 3 is not the head".to_owned(),
        ),
        (
            DraftRefused::IsAnotherDraft(3),
            "the site revision 3 is another draft already".to_owned(),
        ),
        (
            DraftRefused::Title,
            "the title of a draft is one line of 1 to 256 bytes that can be read".to_owned(),
        ),
        (
            DraftRefused::TooMuch(Bound::ChangesInACall),
            "there are at most 1000 changes in one call".to_owned(),
        ),
        (
            DraftRefused::TooMuch(Bound::BytesInACall),
            "there are at most 262144 bytes of keys, reasons and rows in one call".to_owned(),
        ),
        (
            DraftRefused::TooMuch(Bound::ChangesInADraft),
            "there are at most 60000 changes in one draft".to_owned(),
        ),
        (
            DraftRefused::TooMuch(Bound::BytesInADraft),
            "there are at most 16777216 bytes of keys, reasons and rows in one draft".to_owned(),
        ),
        (
            change(NotAChange::NoSuchRecord("fan".to_owned())),
            "the change 2, counted from 0: there is no record with the name \"fan\"".to_owned(),
        ),
        (
            change(NotAChange::Key),
            "the change 2, counted from 0: a row is found by one line of 1 to 256 bytes that can be read"
                .to_owned(),
        ),
        (
            change(NotAChange::Reason),
            "the change 2, counted from 0: a reason is one line of 1 to 1024 bytes that can be read"
                .to_owned(),
        ),
        (
            change(NotAChange::Field(field.clone())),
            format!("the change 2, counted from 0: {field}"),
        ),
        (
            change(NotAChange::Form(form)),
            "the change 2, counted from 0: the document has a null: leave out what is not set".to_owned(),
        ),
        (
            change(NotAChange::TooLong),
            "the change 2, counted from 0: a row has at most 65536 bytes".to_owned(),
        ),
        (
            change(NotAChange::TooDeep),
            "the change 2, counted from 0: the lists and objects of a row stand at most 8 deep in each other"
                .to_owned(),
        ),
        (
            change(NotAChange::RowMoved { row, head: 9 }),
            "the change 2, counted from 0: somebody has changed the row \"operator\" of the record role since you \
             read it: read it in the site revision 9"
                .to_owned(),
        ),
        (
            change(NotAChange::Nothing),
            "the change 2, counted from 0: it changes nothing".to_owned(),
        ),
        (
            DraftRefused::NoSuchChange(5),
            "the draft has no change 5 that counts".to_owned(),
        ),
        (
            DraftRefused::LaterChange {
                change: 1,
                later: 3,
            },
            "take back the change 3 first: it was made after the change 1 and is of the same row".to_owned(),
        ),
    ];
    for (refusal, expected) in &says {
        assert_eq!(refusal.to_string(), *expected);
    }
}

/// The name of a person is in what they write, in what they change and in who they are. None of it is in what goes into
/// the log.
#[test]
fn neither_a_refusal_nor_a_debug_form_shows_what_somebody_wrote() {
    let mut site = Site::new();
    let by = site.by();
    let title = format!("{PERSON} renames the fans");
    let step = open(id(1), &title, &by).unwrap();
    let draft = site.store(&step).unwrap();
    let theirs = named(PERSON);
    let change = RowChange {
        reason: Some(&title),
        ..point("pt_1", Some(&theirs))
    };
    let stored = site.add(draft, &[change]);

    let hidden = |shown: String| {
        assert!(!shown.contains("Ada"), "{shown}");
        assert!(!shown.contains("fans"), "{shown}");
    };
    hidden(format!("{by:?} {:?}", site.read(id(1)).unwrap()));
    hidden(format!("{:?}", site.changes(id(1))));

    let (long, line) = (named(&PERSON.repeat(10_000)), format!("{PERSON}\n"));
    let null = fields(json!({ "name": PERSON, "unit": null }));
    let operated = fields(json!({ "name": PERSON, "held_value": PERSON }));
    let too_long = "Ada fans".repeat(200);
    let refusals = [
        unprepared(open(id(2), &line, &by)),
        refused(site.store(&step)),
        unprepared(site.prepared(draft, &[change])),
        unprepared(site.prepared(stored, &[change])),
        unprepared(site.prepared(stored, &[point("pt_2", Some(&long))])),
        unprepared(site.prepared(stored, &[point("pt_2", Some(&null))])),
        unprepared(site.prepared(stored, &[point("pt_2", Some(&operated))])),
        unprepared(site.prepared(stored, &[point(&line, Some(&theirs))])),
        unprepared(site.prepared(
            stored,
            &[RowChange {
                reason: Some(&too_long),
                ..change
            }],
        )),
        unprepared(site.prepared_on(stored, None, &[point("pt_2", Some(&theirs))])),
    ];
    for refusal in refusals {
        hidden(format!("{refusal} {refusal:?}"));
    }

    site.discard(stored);
    let discarded = site.read(id(1)).unwrap();
    let who = discarded.discarded.as_ref().map(|(who, _)| &who.name);
    assert_eq!(who, Some(&Some(Personal::new(PERSON.to_owned()))));
    hidden(format!("{discarded:?}"));
}
