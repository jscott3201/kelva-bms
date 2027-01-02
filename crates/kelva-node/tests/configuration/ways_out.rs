//! What a refusal advises gets the site out: each kind of advice is held against what the next starts do on that store.
//!
//! The one thing that must not happen is that somebody puts back an older copy of the store although another start would have
//! done: that copy does not know which values the node has on the equipment.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use kelva_base::clock::SimulatedClock;
use kelva_base::id::kind;
use kelva_base::store::{ChangeError, StoreError};
use kelva_model::document::DocumentRefused;
use kelva_model::draft::DraftRefused;
use kelva_model::plan::PlanRefused;
use kelva_model::publish::Refused;
use kelva_model::revision::NotPublished;
use kelva_model::rows::{HeadNotRead, RowId};
use kelva_model::section::Section;
use kelva_node::configuration::{Configuration, check, time_zone_row};
use kelva_node::head::{NoHead, read};
use serde_json::{Value, json};

use crate::asking::with_zone;
use crate::fixture::{Folder, RULE, STATUS, accepted, edit, good, id};
use crate::made_up_zones::{LATER, MadeUpZones};
use crate::no_head::{
    AGAIN, BACK_IN_PLACE, FORMER_FILE, IF_IT_COMES_BACK, LET_IT_WRITE, MAKE_ROOM, NAME_A_ZONE,
    NO_MORE_CHANGES, NO_START_GETS_OUT, OF_ANOTHER_NODE, OF_ANOTHER_PROGRAM, renamed, says,
};
use crate::node_user;
use crate::site_store::SiteStore;
use crate::starts::Starts;

const NOT_FILLED: &str = "the store does not take the site of the node file: ";
const NOT_PUBLISHED: &str = "the start cannot publish the site of the node file: ";
const OPEN: &str = "WHERE state = 'open'";

/// The row of the point that [`renamed`] gives another name, as somebody else would have it.
fn their_name(starts: &Starts) -> (RowId, Value) {
    let head = read(starts.store.store()).unwrap();
    let mut rows = head.rows().iter();
    let (row, fields) = rows
        .find(|(_, fields)| fields.get("name").is_some_and(|it| *it == "Operating mode"))
        .unwrap();
    let mut fields = Value::Object(fields.clone());
    fields["name"] = json!("Theirs");
    (row.clone(), fields)
}

fn role(key: &str) -> (RowId, Value) {
    let (record, key) = ("role".to_owned(), key.to_owned());
    (RowId { record, key }, json!({ "rights": ["read"] }))
}

/// Has a person publish the last of `changes` right after this reading of the clock, and the one before it after so many
/// readings more.
fn publishes_after(
    clock: SimulatedClock,
    mut store: SiteStore,
    reading: usize,
    next: usize,
    mut changes: Vec<(RowId, Value)>,
) {
    let Some((row, after)) = changes.pop() else {
        return;
    };
    clock.clone().after_reading(reading, move || {
        store.publish_as_a_person(&row, &after);
        publishes_after(clock, store, next, next, changes);
    });
}

/// Before which step of a start something happens.
#[derive(Clone, Copy)]
enum Before {
    Filling,
    Publishing,
}

/// The refusal of a start with this file on the store, when this happens before the step.
async fn refused(
    starts: &mut Starts,
    file: &Configuration,
    step: Before,
    happens: impl FnOnce(&mut Starts),
) -> NoHead {
    match step {
        Before::Filling => {
            let difference = starts.wanted(file).await.unwrap().difference;
            let cleared = starts.clear(file).unwrap();
            happens(starts);
            cleared.fill(difference).unwrap_err()
        }
        Before::Publishing => {
            let filled = starts.filled(file).await;
            happens(starts);
            filled.publish().unwrap_err()
        }
    }
}

/// Everything that somebody can do to the draft of this start or to the head, so that this start cannot go on.
#[tokio::test]
async fn what_the_next_start_gets_out_of_by_itself_is_told_so_and_no_copy_is_named() {
    let (old, new) = (accepted(&good()), renamed());
    type Happens = fn(&mut Starts);
    let cases: [(&str, Before, Happens); 6] = [
        ("the row is another one", Before::Filling, |starts| {
            let (row, after) = their_name(starts);
            starts.store.publish_as_a_person(&row, &after);
        }),
        ("the draft is discarded", Before::Publishing, |starts| {
            assert_eq!(starts.clear(&renamed()).unwrap().discarded().discarded, 1);
        }),
        ("another title", Before::Publishing, |starts| {
            starts.by_hand(&format!("UPDATE model_draft SET title = '' {OPEN}"));
        }),
        ("another author", Before::Publishing, |starts| {
            let (row, after) = role("night");
            let theirs = starts.store.draft_of_a_person(&row, &after);
            starts.by_hand(&format!(
                "UPDATE model_draft SET author = (SELECT author FROM model_draft WHERE id = '{theirs}') {OPEN}"
            ));
        }),
        ("an altered entry", Before::Publishing, |starts| {
            starts
                .by_hand("UPDATE base_journal SET at_utc_us = 1 WHERE kind = 'model.draft.opened'");
        }),
        ("no draft", Before::Publishing, |starts| {
            starts.by_hand(&format!(
                "DELETE FROM model_draft_change WHERE draft IN (SELECT id FROM model_draft {OPEN});
                 DELETE FROM model_draft {OPEN}"
            ));
        }),
    ];
    for (case, step, happens) in cases {
        let mut starts = Starts::after(&old).await;
        let refused = refused(&mut starts, &new, step, happens).await;
        let begins = match step {
            Before::Filling => NOT_FILLED,
            Before::Publishing => NOT_PUBLISHED,
        };
        says(&refused, begins, AGAIN);
        starts.start(&new).await.expect(case).expect(case);
        assert_eq!(starts.start(&new).await.unwrap(), None, "{case}");
    }
}

/// Somebody else publishes at each moment of a publication, also of the first one of a site. What they have changed is in the
/// head whatever becomes of this start, and the next one goes by both.
#[tokio::test]
async fn a_change_of_somebody_else_while_a_start_publishes_never_becomes_a_site_that_nobody_has_looked_at()
 {
    let (old, new) = (accepted(&good()), renamed());
    let zone = (time_zone_row(), json!({ "value": "Asia/Tokyo" }));
    for (before, theirs) in [(1, zone), (0, role("night"))] {
        let mut ends = Vec::new();
        for reading in 1.. {
            let mut starts = match before {
                0 => Starts::new(),
                _ => Starts::after(&old).await,
            };
            let filled = starts.filled(&new).await;
            let (clock, store) = (starts.clock.clone(), SiteStore::at(&starts.file()));
            publishes_after(clock, store, reading, 1, vec![theirs.clone()]);
            let published = filled.publish();
            let [revisions, drafts] = starts.count();
            let both = (before + 2).to_string();
            let end = match published {
                Ok(head) => {
                    assert_eq!(head.revision().revision(), before + 1);
                    if revisions != both {
                        // Nobody has published anything meanwhile.
                        break;
                    }
                    // They came right after it, and this start has looked at everything before them.
                    "after it"
                }
                Err(NoHead::NotAsWorkedOut) => "before the look",
                Err(refused) => {
                    let NoHead::NotAlone = refused else {
                        panic!("{refused}");
                    };
                    assert_eq!([&*revisions, &*drafts], [&*both, "0"]);
                    let begins = "the site of the node file is published, and ";
                    says(&refused, begins, AGAIN);
                    "after the look"
                }
            };
            ends.push(end);
            // Whatever it was, the next start keeps their row and publishes only what is not published yet.
            let published = starts.start(&new).await.unwrap();
            assert_eq!(published.is_some(), end == "before the look", "{reading}");
            let head = read(starts.store.store()).unwrap();
            assert_eq!(head.rows()[&theirs.0], *theirs.1.as_object().unwrap());
            assert_eq!(starts.count(), [&*both, "0"], "{reading}");
            assert_eq!(starts.start(&new).await.unwrap(), None);
        }
        ends.dedup();
        assert_eq!(ends, ["before the look", "after the look", "after it"]);
    }
}

/// The new file has no such point any more, and somebody else has an input take it. The next start puts the input of the file
/// in its place. The other causes of this kind need a larger site than a test makes, or a mistake in the node.
#[tokio::test]
async fn what_can_be_the_file_or_a_change_of_somebody_else_needs_another_start_before_the_former_file()
 {
    let text = good();
    let note = &text[text.find("[[points]] # note").unwrap()..text.find("[rule]").unwrap()];
    let (old, new) = (accepted(&text), accepted(&edit(&text, note, "")));
    // After the look at the plan, and before the publication of the file, which refuses theirs.
    for reading in 3..=5 {
        let mut starts = Starts::after(&old).await;
        let filled = starts.filled(&new).await;
        let head = read(starts.store.store()).unwrap();
        let is_the_status = |(row, _): &(&RowId, &_)| row.key == format!("{RULE}/{STATUS}");
        let (row, fields) = head.rows().iter().find(is_the_status).unwrap();
        let mut theirs = Value::Object(fields.clone());
        theirs["point"] = json!(id::<kind::Point>(6).to_string());
        let theirs = vec![(row.clone(), theirs)];
        let (clock, store) = (starts.clock.clone(), SiteStore::at(&starts.file()));
        publishes_after(clock, store, reading, 1, theirs);
        let refused = filled.publish().unwrap_err();
        let begins = format!("{NOT_PUBLISHED}the site configuration would not be valid ");
        says(&refused, &begins, FORMER_FILE);
        starts.start(&new).await.unwrap().unwrap();
        assert_eq!(starts.start(&new).await.unwrap(), None);
    }

    let (section, refused) = (Section::Drivers, DocumentRefused::NotRows);
    for why in [
        PlanRefused::Content { section, refused },
        PlanRefused::TooLarge { by: 1 },
        PlanRefused::HeadTooLarge { by: 1 },
    ] {
        let why = NoHead::NotPublished(Box::new(Refused::Plan(why)));
        says(&why, NOT_PUBLISHED, FORMER_FILE);
    }
}

/// The node file has set a zone that the zone data has no more, and somebody has taken the zone out of the file.
#[tokio::test]
async fn a_zone_that_the_zone_data_has_no_more_gives_way_to_one_in_the_file_unless_a_person_has_set_it()
 {
    let folder = Folder::new();
    let zones = MadeUpZones::at(folder.at("zones"), LATER, &["America/Old_Town"]);
    let text = edit(&good(), "America/Chicago", "America/Old_Town");
    let gone = check(text.as_bytes(), &zones.zones()).unwrap();
    for is_of_a_person in [false, true] {
        let mut starts = Starts::new();
        match is_of_a_person {
            true => {
                starts.start(&with_zone("")).await.unwrap().unwrap();
                starts.person_sets("America/Old_Town");
            }
            false => {
                starts.start(&gone).await.unwrap().unwrap();
            }
        }
        let refused = starts.start(&with_zone("")).await.unwrap_err();
        let begins = "this node cannot use the time zone that the site has in the store, the node file names none, ";
        says(&refused, begins, NAME_A_ZONE);
        assert!(refused.to_string().contains("\"America/Old_Town\""));
        let next = starts.start(&accepted(&good())).await;
        if is_of_a_person {
            let refused = next.unwrap_err();
            says(&refused, "the node cannot run the site ", OF_ANOTHER_NODE);
            let set = "is not used: somebody else has set that of the site";
            assert!(refused.to_string().ends_with(set), "{refused}");
        } else {
            next.unwrap().unwrap();
            assert_eq!(starts.zone().unwrap(), "America/Chicago");
        }
    }
}

#[tokio::test]
async fn a_change_of_the_same_row_and_one_after_the_other_while_a_start_publishes_need_another_start()
 {
    let (old, new) = (accepted(&good()), renamed());
    let mut found = [0, 0];
    for reading in 3..=6 {
        for next in 1..=3 {
            for is_the_same_row in [true, false] {
                let mut starts = Starts::after(&old).await;
                let filled = starts.filled(&new).await;
                let theirs = match is_the_same_row {
                    true => vec![their_name(&starts)],
                    false => vec![role("night"), role("day")],
                };
                let (clock, store) = (starts.clock.clone(), SiteStore::at(&starts.file()));
                publishes_after(clock, store, reading, next, theirs);
                let Err(NoHead::NotPublished(why)) = filled.publish() else {
                    continue;
                };
                match &*why {
                    Refused::Plan(PlanRefused::SameRows { .. }) => found[0] += 1,
                    Refused::KeepsMoving => found[1] += 1,
                    other => panic!("{other}"),
                }
                says(&NoHead::NotPublished(why), NOT_PUBLISHED, AGAIN);
                starts.start(&new).await.unwrap().unwrap();
                assert_eq!(starts.start(&new).await.unwrap(), None);
            }
        }
    }
    assert!(found.iter().all(|count| *count > 0), "{found:?}");
}

/// The site that the store has is sound, so the node runs with the file that says it. Nothing is lost by that.
#[tokio::test]
async fn what_no_start_can_publish_needs_the_former_file_and_the_node_runs_with_it() {
    let (old, new) = (accepted(&good()), renamed());
    // The digest of the one part that the new file changes.
    let twin = {
        let mut twin = Starts::after(&old).await;
        twin.start(&new).await.unwrap().unwrap();
        let sql = "SELECT hex(digest) FROM model_revision_part WHERE revision = 2";
        let [digest] = twin.ask(sql).try_into().unwrap();
        digest
    };
    for does in [
        format!("INSERT INTO model_section_part VALUES (x'{twin}', '{{}}')"),
        "UPDATE model_draft SET site_revision = 2 WHERE state = 'published'".to_owned(),
    ] {
        let mut starts = Starts::after(&old).await;
        starts.by_hand(&does);
        for _ in 0..2 {
            let refused = starts.start(&new).await.unwrap_err();
            let NoHead::NotPublished(why) = &refused else {
                panic!("{refused}");
            };
            let is_it = matches!(
                &**why,
                Refused::Revision(NotPublished::OtherContent(..))
                    | Refused::Draft(DraftRefused::IsAnotherDraft(2))
            );
            assert!(is_it, "{refused}");
            says(&refused, NOT_PUBLISHED, FORMER_FILE);
        }
        assert_eq!(starts.start(&old).await.unwrap(), None);
        assert_eq!(starts.count(), ["1", "0"]);
    }
}

/// Above the head, and under an older number in a section that is empty in the head. Only the next revision would take it.
#[tokio::test]
async fn a_part_that_only_the_next_revision_would_take_leaves_the_former_file_and_a_new_store() {
    let (old, new) = (accepted(&good()), renamed());
    let puts = |number: u32, section: &str| {
        let row = format!("({number}, '{section}', '_', zeroblob(32))");
        format!("INSERT INTO model_revision_part VALUES {row}")
    };
    for (does, says_what) in [
        (
            puts(3, "access"),
            "nothing is published: the node store has the part _ of the section access under ",
        ),
        (
            puts(1, "access"),
            "the site revision 2 is not as it was published: its section access is empty",
        ),
    ] {
        let mut starts = Starts::after(&new).await;
        starts.start(&old).await.unwrap().unwrap();
        starts.by_hand(&does);
        for _ in 0..2 {
            let refused = starts.start(&new).await.unwrap_err();
            says(
                &refused,
                &format!("{NOT_PUBLISHED}{says_what}"),
                NO_MORE_CHANGES,
            );
        }
        // The list of what may be commanded is in no revision.
        let damper = format!("  \"{}\",\n]", id::<kind::Point>(4));
        for former in [good(), edit(&good(), &damper, "]")] {
            assert_eq!(starts.start(&accepted(&former)).await.unwrap(), None);
        }
        assert_eq!(starts.count(), ["2", "0"]);
        // No file has ever run with this one.
        let mut starts = Starts::new();
        starts.by_hand(&does);
        let refused = starts.start(&new).await.unwrap_err();
        says(&refused, NOT_PUBLISHED, NO_MORE_CHANGES);
    }
    // Only one of the two indexes that a reader goes through has this one, and its name is longer than any.
    for index in ["by_part", "by_revision"] {
        let mut starts = Starts::new();
        let index = format!("FROM sqlite_schema WHERE name = 'model_revision_part_{index}'");
        starts.by_hand(&format!(
            "PRAGMA ignore_check_constraints = ON; INSERT INTO model_revision_part VALUES (1, 'drivers', 'zzz', NULL);
             CREATE TEMP TABLE was AS SELECT * {index}; PRAGMA writable_schema = ON; DELETE {index};
             PRAGMA writable_schema = RESET; DELETE FROM model_revision_part; PRAGMA writable_schema = ON;
             INSERT INTO sqlite_schema SELECT * FROM was; PRAGMA writable_schema = RESET;"
        ));
        let refused = starts.start(&old).await.unwrap_err();
        assert!(
            refused
                .to_string()
                .contains(" a part that cannot be read under "),
            "{refused}"
        );
        says(&refused, NOT_PUBLISHED, NO_MORE_CHANGES);
        assert_eq!(starts.count()[0], "0");
    }
}

#[tokio::test]
async fn what_every_start_meets_again_is_told_so_and_a_copy_is_the_last_thing_named() {
    let (old, new) = (accepted(&good()), renamed());
    let mut starts = Starts::after(&old).await;
    let no_hash = "PRAGMA ignore_check_constraints = 1;
         UPDATE base_journal SET hash = x'00' WHERE sequence = (SELECT max(sequence) FROM base_journal)";
    let first = refused(&mut starts, &new, Before::Filling, |starts| {
        starts.by_hand(no_hash);
    });
    let first = first.await;
    for refused in [first, starts.start(&new).await.unwrap_err()] {
        says(&refused, NOT_FILLED, NO_START_GETS_OUT);
        assert!(
            refused
                .to_string()
                .contains("the last entry of the node journal")
        );
    }

    let mut starts = Starts::after(&old).await;
    let another = "ALTER TABLE model_draft ADD COLUMN more INTEGER";
    let first = refused(&mut starts, &new, Before::Publishing, |starts| {
        starts.by_hand(another);
    });
    let begins = "the store cannot be opened for the site of the node file: the table model_draft ";
    says(&first.await, begins, OF_ANOTHER_NODE);
    let begins = "the site configuration in the store cannot be read: the table model_draft ";
    let refused = starts.start(&new).await.unwrap_err();
    says(&refused, begins, OF_ANOTHER_NODE);

    // What only another version can have published.
    let mut starts = Starts::new();
    let theirs = json!({ "role": { "night": { "rights": ["read"] } } });
    starts.store.put(&[(Section::Settings, theirs)]);
    let begins = "the site configuration in the store cannot be read: ";
    let refused = starts.start(&new).await.unwrap_err();
    let is_it = matches!(
        refused,
        NoHead::NotRead(HeadNotRead::OutsideItsSection { .. })
    );
    assert!(is_it, "{refused}");
    says(&refused, begins, OF_ANOTHER_NODE);
    let too_large = NoHead::NotRead(HeadNotRead::TooLarge { by: 1 });
    says(&too_large, begins, OF_ANOTHER_NODE);
}

#[tokio::test]
async fn a_store_that_is_not_at_its_path_goes_back_there_before_another_start() {
    let new = renamed();
    let mut starts = Starts::after(&accepted(&good())).await;
    let (file, away) = (starts.file(), starts.file().with_extension("away"));
    let refused = refused(&mut starts, &new, Before::Publishing, |_| {
        fs::rename(&file, &away).unwrap();
    });
    let begins = "the store cannot be opened for the site of the node file: the node store or its log is not at its path";
    says(&refused.await, begins, BACK_IN_PLACE);
    fs::rename(&away, &file).unwrap();
    starts.start(&new).await.unwrap().unwrap();
    assert_eq!(starts.count(), ["2", "0"]);
}

/// The log beside the store has what was stored last, or all of it as here.
#[tokio::test]
async fn a_store_without_its_log_is_none_and_a_copy_is_named_for_when_nothing_can_be_put_back() {
    let (old, new) = (accepted(&good()), renamed());
    let mut starts = Starts::after(&old).await;
    let folders = [Folder::new(), Folder::new()];
    let [copy, alone] = folders;
    let [store, log] = ["node.db", "node.db-wal"];
    for name in [store, log] {
        fs::copy(starts.file().with_file_name(name), copy.at(name)).unwrap();
    }
    let refused = refused(&mut starts, &new, Before::Publishing, |starts| {
        fs::remove_file(starts.file().with_file_name(log)).unwrap();
    });
    let begins = "the store cannot be opened for the site of the node file: the node store or its log is not at its path";
    says(&refused.await, begins, BACK_IN_PLACE);
    fs::copy(starts.file(), alone.at(store)).unwrap();
    for (folder, revisions) in [(alone, "1"), (copy, "2")] {
        let mut starts = Starts::on(folder);
        starts.start(&new).await.unwrap().unwrap();
        assert_eq!(starts.count(), [revisions, "0"]);
    }
}

#[tokio::test]
async fn a_store_that_the_node_may_not_read_or_write_needs_its_permissions_and_no_copy() {
    if node_user::is_root() {
        eprintln!("not checked: root may read and write every file");
        return;
    }
    let (old, new) = (accepted(&good()), renamed());
    for (mode, way) in [(0o000, IF_IT_COMES_BACK), (0o400, LET_IT_WRITE)] {
        let mut starts = Starts::after(&old).await;
        let set = |starts: &Starts, mode| {
            for name in ["node.db", "node.db-wal", "node.db-shm"] {
                let file = starts.file().with_file_name(name);
                fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
            }
        };
        let refused = refused(&mut starts, &new, Before::Publishing, |starts| {
            set(starts, mode);
        });
        says(&refused.await, "the st", way);
        let again = starts.start(&new).await.unwrap_err();
        says(&again, "the ", way);
        set(&starts, 0o600);
        starts.start(&new).await.unwrap().unwrap();
        assert_eq!(starts.count(), ["2", "0"]);
    }
}

/// Errors that no test can have the disk make, and two that these steps do not meet.
#[test]
fn an_error_of_the_disk_names_what_a_person_can_do_about_it_and_another_start_before_a_copy() {
    let not_open = |why| StoreError::NotOpen(Box::new(why));
    for (error, way) in [
        (StoreError::Full, MAKE_ROOM),
        (not_open(StoreError::Full), MAKE_ROOM),
        (StoreError::ReadOnly, LET_IT_WRITE),
        (StoreError::Busy, AGAIN),
        (
            StoreError::Sqlite("disk I/O error".to_owned()),
            IF_IT_COMES_BACK,
        ),
        (StoreError::OtherProgram, OF_ANOTHER_PROGRAM),
        (StoreError::NoTable, OF_ANOTHER_NODE),
    ] {
        let not_known = Refused::NotKnown(error.clone());
        says(
            &NoHead::NotPublished(Box::new(not_known)),
            &format!("{NOT_PUBLISHED}nobody knows whether it is published: "),
            way,
        );
        let not_known = ChangeError::NotKnown(error.clone());
        let not_stored = ChangeError::NotStored(DraftRefused::Store(error));
        for why in [not_known, not_stored] {
            says(
                &NoHead::NotDiscarded(why),
                "the drafts that earlier starts have left in the store cannot be discarded: ",
                way,
            );
        }
    }
}
