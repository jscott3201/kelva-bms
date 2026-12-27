//! The power goes after any change that a start makes on the disk, and the next start finishes what this one has begun.

use std::fs;

use kelva_model::section::Section;
use kelva_node::configuration::{Configuration, rows_of};
use kelva_node::head::read;
use serde_json::{Map, Value, json};

use crate::fixture::{Folder, accepted, edit, good, id};
use crate::rows::as_json;
use crate::starts::Starts;

/// The files of the store: the database and its log.
fn files(starts: &Starts) -> [Vec<u8>; 2] {
    let store = starts.file();
    [store.clone(), store.with_file_name("node.db-wal")].map(|file| fs::read(file).unwrap())
}

/// How long the log is after each change that it has.
fn changes(log: &[u8]) -> Vec<usize> {
    const HEAD: usize = 32;
    let number = |at: usize| u32::from_be_bytes(log[at..at + 4].try_into().unwrap());
    let frame = 24 + number(8) as usize;
    let ends = (HEAD..log.len()).step_by(frame);
    // The last page of a change says how large the database is then, and the others say 0.
    let ends = ends.filter(|at| {
        assert_eq!(
            log[at + 8..at + 16],
            log[16..24],
            "a frame of an earlier log"
        );
        number(at + 4) != 0
    });
    ends.map(|at| at + frame).collect()
}

/// How many revisions the store has, and what it has of the newest draft.
fn state(starts: &Starts) -> String {
    let sql = "\
SELECT state || iif(filling IS NULL, '', ', marked') || ', ' || count(change.draft) || ' changes'
FROM model_draft LEFT JOIN model_draft_change AS change ON change.draft = model_draft.id
GROUP BY model_draft.id ORDER BY model_draft.rowid DESC LIMIT 1";
    let newest = starts.ask(sql).pop();
    let [revisions, _] = starts.count();
    format!("{revisions}: {}", newest.unwrap_or_default())
}

/// Cuts a start with the new file off after each of its changes. Whichever file the next start has, the site is as that file
/// says after it, with one revision at most for all of it and no open draft. Gives what each cut has left.
async fn cut_off(mut starts: Starts, old: &Configuration, new: &Configuration) -> Vec<String> {
    let [store, before] = files(&starts);
    starts.start(new).await.unwrap().unwrap();
    let [same, log] = files(&starts);
    let is_all_there = same == store && log.starts_with(&before);
    assert!(is_all_there, "the log has every change");
    let ends = changes(&log).into_iter().filter(|end| *end >= before.len());
    let mut left = Vec::new();
    for end in ends {
        let mut states = Vec::new();
        for file in [new, old] {
            let folder = Folder::new();
            fs::write(folder.at("node.db"), &store).unwrap();
            fs::write(folder.at("node.db-wal"), &log[..end]).unwrap();
            let mut next = Starts::on(folder);
            let was = state(&next);
            let rows = rows_of(file.site()).unwrap();
            let differs = *read(next.store.store()).unwrap().rows() != rows;
            let published = next.start(file).await.unwrap();
            assert_eq!(published.is_some(), differs, "{was:?}");
            let revisions: u32 = was.split(':').next().unwrap().parse().unwrap();
            let count = revisions + u32::from(differs);
            assert_eq!(next.count(), [count.to_string(), "0".to_owned()], "{was:?}");
            assert_eq!(*read(next.store.store()).unwrap().rows(), rows);
            assert_eq!(next.start(file).await.unwrap(), None);
            states.push(was);
        }
        assert_eq!(states[0], states[1]);
        left.push(states.remove(0));
    }
    left
}

#[tokio::test]
async fn a_start_that_is_cut_off_after_any_of_its_changes_is_finished_by_the_next_one() {
    let old = accepted(&good());
    let renamed = edit(&good(), "Operating mode", "Mode");
    let new = accepted(&edit(&renamed, "Outdoor air damper", "Damper"));
    let first = cut_off(Starts::new(), &new, &old).await;
    let rows = rows_of(old.site()).unwrap().len();
    let expected = [
        "0: ",
        "0: open, marked, 0 changes",
        &format!("0: open, {rows} changes"),
        &format!("1: published, {rows} changes"),
    ];
    assert_eq!(first, expected);

    let second = cut_off(Starts::after(&old).await, &old, &new).await;
    let expected = [
        expected[3],
        "1: open, marked, 0 changes",
        "1: open, 2 changes",
        "2: published, 2 changes",
    ];
    assert_eq!(second, expected);
}

/// A head by hand with more rows to take away than one call brings, because no file has as many.
#[tokio::test]
async fn a_draft_that_takes_two_calls_is_finished_too_when_only_the_first_one_is_there() {
    let file = accepted(&good());
    let rows = rows_of(file.site()).unwrap();
    let mut starts = Starts::new();
    let sections = Section::ALL.map(|section| {
        let mut records = as_json(&rows, |it| it == section);
        if section == Section::Drivers {
            let network = id::<kelva_base::id::kind::Network>(1).to_string();
            let row = records["network"][&network].clone();
            let more = (0..1_500_u32).map(|it| (format!("more {it}"), row.clone()));
            let more: Map<String, Value> = more.collect();
            records["network"].as_object_mut().unwrap().extend(more);
        }
        (section, json!(records))
    });
    starts.store.put(&sections);
    let states = cut_off(starts, &file, &file).await;
    let expected = [
        "1: ",
        "1: open, marked, 0 changes",
        "1: open, marked, 1000 changes",
        "1: open, 1500 changes",
        "2: published, 1500 changes",
    ];
    assert_eq!(states, expected);
}
