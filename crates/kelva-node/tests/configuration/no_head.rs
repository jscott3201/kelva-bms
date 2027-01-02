//! Why a start has no head to run by: every refusal says what is wrong and what to do, and leaves what the next start
//! finishes.

use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::store::BUSY_TIMEOUT;
use kelva_base::text::is_unsafe;
use kelva_model::section::Section;
use kelva_node::configuration::{Configuration, rows_of};
use kelva_node::head::NoHead;
use serde_json::json;

use crate::fixture::{accepted, edit, good};
use crate::rows::as_json;
use crate::starts::Starts;

/// The ways out that a refusal can name. `ways_out.rs` holds each against what the next start does.
pub const AGAIN: &str = "Close every other program that has the store open, and start the node again, which begins anew";
pub const MAKE_ROOM: &str = "Make room on the disk, and start the node again";
pub const LET_IT_WRITE: &str = "Let the user that runs the node write to the store, to the files beside it and to their folder, and \
     start the node again. If the file system has become read-only by itself, the disk fails";
pub const BACK_IN_PLACE: &str = "Put the store and the files beside it back to where they were, and only then start the node again. A \
     store without the log beside it counts as none: what was stored last is missing, or everything. Where there is none, \
     the node begins with an empty one. Only if the files are gone for good: ";
pub const FORMER_FILE: &str = "Only if it says the same again, this node file cannot be published in this store: put back the one with \
     which the node ran last, or, if nobody has it any more, take back what was changed in it since. If the node ran last \
     in another version, start that one. If none has ever run with this store, name a new one as `path` in `[store]`";
pub const IF_IT_COMES_BACK: &str = "Start the node again. If it says the same again, see that the user that runs the node may read and \
     write the store, the files beside it and their folder. Only if that does not help either, the disk fails or the store \
     is damaged: ";
pub const OF_ANOTHER_NODE: &str = "Start the version of the node that has written the store. Only if none has, somebody has changed it: ";
pub const OF_ANOTHER_PROGRAM: &str = "Look first at `path` in `[store]` of the node file. ";
pub const NAME_A_ZONE: &str = "Name the time zone of the site in the node file, as `time_zone` in `[site]`, and start the node again. ";
pub const NO_START_GETS_OUT: &str = "Starting the node again does not help: ";
pub const NO_MORE_CHANGES: &str = "If no node has ever run with this store, name a new one as `path` in `[store]`. If nobody has the node \
     file any more with which the node ran last, take back what was changed in it since. If the node ran last in another \
     version, start that one. If the change was to keep the node from writing to a point, or from writing some values to \
     it, take the point out of the `allow_list` of the file that you start the node with, before you start it. The allow \
     list and the levels can still be changed. Put back the node file with which the node ran last. With it the node goes \
     on as before, but nothing of the site can be changed in this store any more. Before something has to be changed: ";
const WAYS_OUT: [&str; 11] = [
    AGAIN,
    MAKE_ROOM,
    LET_IT_WRITE,
    BACK_IN_PLACE,
    FORMER_FILE,
    IF_IT_COMES_BACK,
    OF_ANOTHER_NODE,
    OF_ANOTHER_PROGRAM,
    NAME_A_ZONE,
    NO_START_GETS_OUT,
    NO_MORE_CHANGES,
];
/// The last thing that these name. The values on the equipment come before the copy, which does not know of them.
const WITH_A_COPY: [&str; 5] = [
    BACK_IN_PLACE,
    IF_IT_COMES_BACK,
    OF_ANOTHER_NODE,
    NO_START_GETS_OUT,
    NO_MORE_CHANGES,
];
const THE_COPY: &str = "look first for the values that the node has on the equipment, and release them on the device. Then put back a \
     copy of the store. Everything since that copy is lost then, also the record of those values. The guide has the steps, \
     under \"Put back a copy of the store\"";

pub fn renamed() -> Configuration {
    accepted(&edit(&good(), "Operating mode", "Quiet hours"))
}

/// Asserts that the refusal says this, names this way out and no other one, and shows nothing that a person has written. A
/// person waits in the log for `the node runs`, so no refusal has that.
#[track_caller]
pub fn says(refused: &NoHead, begins: &str, way_out: &str) {
    let (text, debug) = (refused.to_string(), format!("{refused:?}"));
    assert!(text.starts_with(begins), "{text}");
    assert!(!text.contains("the node runs"), "{text}");
    let ways = WAYS_OUT.into_iter().filter(|it| text.contains(it));
    assert_eq!(ways.collect::<Vec<_>>(), [way_out], "{text}");
    let has_a_copy = WITH_A_COPY.contains(&way_out);
    assert_eq!(text.contains("a copy"), has_a_copy, "{text}");
    let with_a_copy = format!("{way_out}{THE_COPY}");
    assert!(!has_a_copy || text.contains(&with_a_copy), "{text}");
    assert!(!text.replace('\n', "").contains(is_unsafe), "{text:?}");
    let written = good();
    let written = written.lines().filter_map(|line| {
        let (key, value) = line.split_once(" = ")?;
        ["name", "device_fault_reason"]
            .contains(&key)
            .then_some(value.trim_matches('"'))
    });
    let written: Vec<_> = written.chain(["Quiet hours"]).collect();
    assert_eq!(written.len(), 8);
    for it in written {
        assert!(!text.contains(it) && !debug.contains(it), "{text}\n{debug}");
    }
}

/// Every section, because damage in one that no part runs by keeps the next revision from being made as well.
#[tokio::test]
async fn a_head_that_is_damaged_or_unknown_in_any_section_is_refused_and_nothing_is_written() {
    let file = accepted(&good());
    for section in Section::ALL {
        let mut starts = Starts::after(&file).await;
        let name = section.name();
        let of_parts = format!("SELECT digest FROM model_revision_part WHERE section = '{name}'");
        // One that is empty has no part that somebody could alter, and gets one.
        let is_empty = starts
            .ask(&format!("SELECT hex(digest) FROM ({of_parts})"))
            .is_empty();
        starts.by_hand(&if is_empty {
            format!("INSERT INTO model_revision_part SELECT 1, '{name}', '_', digest FROM model_section_part LIMIT 1")
        } else {
            format!("UPDATE model_section_part SET document = document || ' ' WHERE digest IN ({of_parts})")
        });
        let refused = starts.start(&renamed()).await.unwrap_err();
        assert!(matches!(refused, NoHead::NotRead(_)), "{refused:?}");
        let begins = "the site configuration in the store cannot be read: the site revision 1 is not as it was published: ";
        says(&refused, begins, NO_START_GETS_OUT);
        assert_eq!(starts.count(), ["1", "0"]);

        // One that another version of the node has published.
        let mut starts = Starts::new();
        let rows = rows_of(file.site()).unwrap();
        let sections = Section::ALL.map(|it| {
            let mut records = as_json(&rows, |of| of == it);
            if it == section {
                records["pump"] = json!({ "P1": { "name": "Quiet hours" } });
            }
            (it, records)
        });
        starts.store.put(&sections);
        let refused = starts.start(&file).await.unwrap_err();
        assert!(matches!(refused, NoHead::NotWanted { .. }), "{refused:?}");
        let begins = "the node cannot run the site that the node file and the store make together, and nothing was changed.";
        says(&refused, begins, OF_ANOTHER_NODE);
        let finding = "\npump \"P1\": there is no such record (no_such_record)\n1 finding";
        assert!(refused.to_string().ends_with(finding), "{refused}");
        assert_eq!(starts.count(), ["1", "0"]);
    }
}

#[tokio::test]
async fn a_store_that_does_not_take_a_step_refuses_the_start_and_the_next_one_finishes_it() {
    let fails =
        |on: &str| format!("CREATE TRIGGER fails BEFORE {on} BEGIN SELECT RAISE(ABORT, 'no'); END");
    let (old, new) = (accepted(&good()), renamed());
    let finishes = async |mut starts: Starts, open| {
        assert_eq!(starts.count(), ["1", open]);
        starts.by_hand("DROP TRIGGER IF EXISTS fails");
        starts.start(&new).await.unwrap().unwrap();
        assert_eq!(starts.count(), ["2", "0"]);
    };

    let no_id = NoHead::NoId.to_string();
    assert!(no_id.contains("Start the node again, and the machine if that does not help"));
    // The opening of the draft, and then its filling.
    for on in ["INSERT ON model_draft", "INSERT ON model_draft_change"] {
        let starts = Starts::after(&old).await;
        let difference = starts.wanted(&new).await.unwrap().difference;
        let cleared = starts.clear(&new).unwrap();
        starts.by_hand(&fails(on));
        let refused = cleared.fill(difference).unwrap_err();
        let begins = "the store does not take the site of the node file: ";
        says(&refused, begins, OF_ANOTHER_NODE);
        finishes(starts, "0").await;
    }

    let another_step = "UPDATE model_draft SET revision = 3 WHERE state = 'open'";
    let altered = "UPDATE model_revision SET summary = 'Quiet hours'";
    for (does, begins, way_out) in [
        (
            &*fails("INSERT ON model_revision"),
            "the store cannot be opened for the site of the node file: ",
            OF_ANOTHER_NODE,
        ),
        (
            another_step,
            "somebody else has changed the site configuration in the store while the node started",
            AGAIN,
        ),
        (
            altered,
            "the start cannot publish the site of the node file: ",
            IF_IT_COMES_BACK,
        ),
    ] {
        let starts = Starts::after(&old).await;
        let filled = starts.filled(&new).await;
        starts.by_hand(does);
        says(&filled.publish().unwrap_err(), begins, way_out);
        if does != altered {
            finishes(starts, "1").await;
            continue;
        }
        // It says that again, and before anything is written.
        let mut starts = starts;
        let refused = starts.start(&new).await.unwrap_err();
        let begins = "the site configuration in the store cannot be read: ";
        says(&refused, begins, NO_START_GETS_OUT);
    }
}

/// Each start leaves one at most, so somebody has put them there.
#[tokio::test]
async fn more_open_drafts_of_the_node_file_than_there_may_be_refuse_the_start_and_say_what_to_do() {
    let file = accepted(&good());
    let mut starts = Starts::after(&file).await;
    let _ = starts.filled(&renamed()).await;
    starts.by_hand(
        "WITH RECURSIVE many(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM many WHERE n < 100)
         INSERT INTO model_draft SELECT id || n, title, author, opened_utc_us, state, revision, site_revision,
             discarded_utc_us, discarded_by, filling, filling_first, filling_last, filling_changes
         FROM model_draft, many WHERE state = 'open'",
    );
    assert_eq!(starts.count(), ["1", "101"]);
    let refused = starts.start(&file).await.unwrap_err();
    says(
        &refused,
        "the store has more open drafts of the node file than the starts of a node can leave: there are at most 100 ",
        NO_START_GETS_OUT,
    );
    assert_eq!(starts.count(), ["1", "101"]);
}

/// A step makes up to four changes, and each can wait as long. Together they have to stay below the 20 s of a step.
#[tokio::test]
async fn a_store_that_another_program_keeps_busy_is_refused_sooner_than_any_other_change() {
    let file = renamed();
    let mut starts = Starts::after(&accepted(&good())).await;
    let difference = starts.wanted(&file).await.unwrap().difference;
    let cleared = starts.clear(&file).unwrap();
    let other = rusqlite::Connection::open(starts.file()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let clock = Clock::system();
    let since = |began| clock.now().monotonic().checked_duration_since(began);
    // Two starts, of which one has come further.
    let [(not_filled, fills), (not_discarded, discards)] = std::thread::scope(|scope| {
        let fills = scope.spawn(|| {
            let began = clock.now().monotonic();
            let refused = cleared.fill(difference).unwrap_err();
            (refused, since(began).unwrap())
        });
        let began = clock.now().monotonic();
        let refused = starts.clear(&file).unwrap_err();
        let discards = (refused, since(began).unwrap());
        [fills.join().unwrap(), discards]
    });
    // A change without the shorter limit never takes less than that time. The faster one counts, because a busy machine can
    // hold up either.
    let faster = fills.min(discards);
    assert!(faster < BUSY_TIMEOUT, "{fills:?} {discards:?}");
    assert!(faster > Duration::from_secs(1), "{fills:?} {discards:?}");
    other.execute_batch("ROLLBACK").unwrap();
    let begins = "the store does not take the site of the node file: ";
    says(&not_filled, begins, AGAIN);
    let begins = "the drafts that earlier starts have left in the store cannot be discarded: ";
    says(&not_discarded, begins, AGAIN);
    assert_eq!(starts.count(), ["1", "0"]);
    starts.start(&file).await.unwrap().unwrap();
}
