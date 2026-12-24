//! A process that is killed while it takes a rule in, and the start after it.

use std::io::{BufRead, BufReader, stdin};
use std::process::{Command, Stdio};

use super::*;

/// Where the folder of the node is, for the process that is to be killed.
const FOLDER: &str = "KELVA_RUNTIME_TEST_TAKES_A_RULE_IN_AT";

/// Where it is to be killed.
const PLACE: &str = "KELVA_RUNTIME_TEST_IS_KILLED";

/// When everything is written and the change has not ended, and when it has.
const PLACES: [&str; 2] = ["in the middle of the change", "after the change"];

/// The size of a rule of the library.
fn large(made: &[u8]) -> Vec<u8> {
    [made, &[b' '; 200_000]].concat()
}

/// Says where this process is, and waits for its end when that is where it is to be killed.
fn says(place: &str) {
    if std::env::var(PLACE).is_ok_and(|it| it == place) {
        println!("\n{place}");
        // Nothing comes when nobody is there any more who would kill it.
        let _ = stdin().read_line(&mut String::new());
        std::process::exit(1);
    }
}

#[test]
#[ignore = "another test starts it as a process of its own, and kills it"]
fn a_process_that_takes_a_rule_in() {
    let Some(folder) = std::env::var_os(FOLDER) else {
        return;
    };
    let mut node = Node::at(Folder(folder.into()));
    let (cxf, identity, by) = (large(MADE.cxf), MADE.identity(), node.by());
    let identity = ProgramIdentity {
        key: ProgramKey::of(&cxf),
        ..identity
    };
    let files = (MADE.vectors, MADE.card);
    let rule = LibraryRule::from_parts(MADE.bundle_id, &cxf, files, &identity).unwrap();
    let stored = node.writer.change(|change| {
        take_in(change, &rule, id(1), &by)?;
        says(PLACES[0]);
        Ok::<_, Refused>(())
    });
    stored.unwrap();
    says(PLACES[1]);
}

#[test]
fn a_kill_leaves_all_of_a_rule_or_nothing_and_the_next_start_takes_it_in() {
    for (place, is_there) in PLACES.into_iter().zip([false, true]) {
        // Nobody else has the store open, so the start finds the log as the killed process has left it.
        let Node { folder, writer, .. } = Node::new();
        drop(writer);
        let name = "record::tests::killed::a_process_that_takes_a_rule_in";
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--ignored", "--nocapture"])
            .env(PLACE, place)
            .env(FOLDER, &folder.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // Its input stays open until it is killed.
        let input = process.stdin.take();
        let mut said = BufReader::new(process.stdout.take().unwrap()).lines();
        let came = said.any(|line| line.unwrap() == place);
        process.kill().unwrap();
        process.wait().unwrap();
        drop(input);
        assert!(came, "it never was {place}");

        let mut node = Node::at(folder);
        let count = i64::from(is_there);
        let left = [count, count, count, 2 * count];
        let entries = usize::from(is_there);
        assert_eq!(
            (node.rows(), node.entries().len()),
            (left, entries),
            "{place}"
        );
        let cxf = large(MADE.cxf);
        let made = MADE.with(|it| it.cxf = &cxf);
        let expected = if is_there { id(1) } else { id(2) };
        assert_eq!(node.takes_in(made, 2), Ok(expected));
        assert_eq!((node.rows(), node.entries().len()), ([1, 1, 1, 2], 1));
        let found = node.read(|moment| revision(moment, made.key()));
        assert_eq!(found.unwrap().unwrap().cxf, cxf);
    }
}
