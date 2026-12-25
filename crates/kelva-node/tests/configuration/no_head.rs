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

const DAMAGED: &str =
    "With any other words the store is damaged or was changed: put back a copy of it";

fn renamed() -> Configuration {
    accepted(&edit(&good(), "Operating mode", "Quiet hours"))
}

/// Asserts that the refusal says this and nothing that a person has written.
#[track_caller]
fn says(refused: &NoHead, begins: &str, to_do: &str) {
    let (text, debug) = (refused.to_string(), format!("{refused:?}"));
    assert!(text.starts_with(begins), "{text}");
    assert!(text.contains(to_do), "{text}");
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
        let digest = starts.ask(&format!(
            "SELECT sections ->> '{}' FROM model_revision",
            section.name()
        ));
        let digest = digest[0].rsplit(':').next().unwrap().to_owned();
        starts.by_hand(&format!(
            "UPDATE model_section_document SET document = document || ' ' WHERE lower(hex(digest)) = '{digest}'"
        ));
        let refused = starts.start(&renamed()).await.unwrap_err();
        assert!(matches!(refused, NoHead::NotRead(_)), "{refused:?}");
        // The empty sections are one document, and the first of them is named.
        let begins = "the site configuration in the store cannot be read: the site revision 1 is not as it was published: its section ";
        says(&refused, begins, DAMAGED);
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
        assert!(matches!(refused, NoHead::NotWanted(_)), "{refused:?}");
        let begins = "the node cannot run the site that the node file and the store make together, and nothing was changed.";
        says(
            &refused,
            begins,
            "start the version of the node that wrote it",
        );
        let finding = "\npump \"P1\": there is no such record (no_such_record)\n1 finding";
        says(&refused, begins, finding);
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

    says(
        &NoHead::NoId,
        "the operating system gives no random numbers",
        "Start the node again",
    );
    // The opening of the draft, and then its filling.
    for on in ["INSERT ON model_draft", "INSERT ON model_draft_change"] {
        let starts = Starts::after(&old).await;
        let difference = starts.wanted(&new).await.unwrap().difference;
        let cleared = starts.clear(&new).unwrap();
        starts.by_hand(&fails(on));
        let refused = cleared.fill(difference).unwrap_err();
        let begins = "the store does not take the site of the node file: ";
        says(&refused, begins, DAMAGED);
        finishes(starts, "0").await;
    }

    let another_step = "UPDATE model_draft SET revision = 3 WHERE state = 'open'";
    let altered = "UPDATE model_revision SET summary = 'Quiet hours'";
    for (does, begins, to_do) in [
        (
            &*fails("INSERT ON model_revision"),
            "the store cannot be opened for the site of the node file: ",
            DAMAGED,
        ),
        (
            another_step,
            "somebody else has changed the site configuration in the store while the node started",
            "Close every other program that has the store open, and start the node again",
        ),
        (
            altered,
            "the start cannot publish the site of the node file: ",
            DAMAGED,
        ),
    ] {
        let starts = Starts::after(&old).await;
        let filled = starts.filled(&new).await;
        starts.by_hand(does);
        says(&filled.publish().unwrap_err(), begins, to_do);
        if does != altered {
            finishes(starts, "1").await;
        }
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
        "Somebody has changed the store, so put back a copy of it",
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
    let to_do = "If another program keeps the store busy, close that program.";
    let begins = "the store does not take the site of the node file: ";
    says(&not_filled, begins, to_do);
    let begins = "the drafts that earlier starts have left in the store cannot be discarded: ";
    says(&not_discarded, begins, to_do);
    assert_eq!(starts.count(), ["1", "0"]);
    starts.start(&file).await.unwrap().unwrap();
}
