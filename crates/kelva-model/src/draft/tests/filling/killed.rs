//! A process that is killed while it fills a draft, and the start after it.

use std::io::{BufRead, BufReader, Write, stdin};
use std::process::{Child, Command, Stdio};

use super::*;
use crate::revision::tests::Folder;

/// Where the folder of the site is, for the process that is to be killed.
const FOLDER: &str = "KELVA_MODEL_TEST_FILLS_A_DRAFT_IN";

/// Between its first call and its last one, and when the last one has written everything and has not ended.
const PLACES: [&str; 2] = ["between two calls", "in the middle of a call"];

/// Says where this process is, and waits until it may go on.
fn says(place: &str) {
    println!("\n{place}");
    let mut line = String::new();
    // Nothing comes when nobody is there any more who would kill it.
    if stdin().read_line(&mut line).unwrap() == 0 {
        std::process::exit(1);
    }
}

#[test]
#[ignore = "another test starts it as a process of its own, and kills it"]
fn a_process_that_fills_a_draft() {
    let Some(folder) = std::env::var_os(FOLDER) else {
        return;
    };
    let mut site = Site::at(Folder::of_another_process(folder.into()));
    let filler = site.opens_to_fill(1, 4).unwrap();
    let filler = partly(site.fills(filler, 1..3));
    says(PLACES[0]);
    let (by, rows) = (site.by(), new_points(3..5));
    let changes = changes_of_points(&rows);
    let writer = &mut site.writer;
    let step = writer.read(|moment| filler.prepared(moment, &changes, Source::Node, &by));
    let step = step.unwrap();
    let stored = writer.change(|change| {
        let (_, is_whole) = filler.stored(change, &step)?;
        assert!(is_whole);
        says(PLACES[1]);
        Ok::<_, DraftRefused>(())
    });
    stored.unwrap();
}

/// Starts the process on this site, and kills it when it says that it is at `place`.
fn killed_at(folder: &Folder, place: &str) {
    let name = "draft::tests::filling::killed::a_process_that_fills_a_draft";
    let mut process = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--ignored", "--nocapture"])
        .env(FOLDER, folder.file().parent().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let is_there = goes_to(&mut process, place);
    process.kill().unwrap();
    process.wait().unwrap();
    assert!(is_there, "it never was {place}");
}

/// Lets the process go on until it is at `place`.
fn goes_to(process: &mut Child, place: &str) -> bool {
    let mut goes_on = process.stdin.take().unwrap();
    let says = BufReader::new(process.stdout.take().unwrap());
    let mut places = says.lines().map(Result::unwrap);
    for at in PLACES {
        if !places.any(|line| line == at) {
            return false;
        }
        if at == place {
            // Its input stays open until it is killed.
            process.stdin = Some(goes_on);
            return true;
        }
        writeln!(goes_on).unwrap();
    }
    false
}

#[test]
fn a_kill_leaves_a_draft_that_nobody_goes_on_with_and_that_can_be_discarded() {
    for place in PLACES {
        // Nobody else has the store open, so the start finds the log as the killed process has left it.
        let Site { folder, writer, .. } = Site::new();
        drop(writer);
        killed_at(&folder, place);
        assert!(folder.length_of_log() > 0);
        let mut site = Site::at(folder);
        assert_eq!(site.filled(1), (2, OPEN, Some(marked(4))), "{place}");
        let at = site.read(id(1)).unwrap().at;
        let blower = named("Blower");
        let add = site.prepared(at, &[point("pt_1", Some(&blower))]);
        assert_eq!(unprepared(add), DraftRefused::BeingFilled(marked(4)));
        // What fills it cannot open it again.
        let taken = cleaned_up(DraftRefused::IdTaken(id(1)));
        assert_eq!(not_filled(site.opens_to_fill(1, 4)), taken);
        site.discard(at);
        let again = site.opens_to_fill(2, 4).unwrap();
        whole(site.fills(again, 1..5));
    }
}
