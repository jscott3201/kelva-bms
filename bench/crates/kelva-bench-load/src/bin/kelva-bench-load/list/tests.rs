//! That a reader finds the whole list or none, and that no run takes the file of another.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::*;
use crate::tests::Folder;

const LIST: &str = "devices.json";
const UNFINISHED: &str = "devices.json.unfinished";

fn places() -> [Place; 2] {
    [(47_809, 10_001), (47_811, 10_002)].map(|(port, instance)| Place {
        address: Ipv4Addr::LOCALHOST,
        port,
        instance,
    })
}

#[test]
fn the_list_is_there_as_a_whole_once_it_is_written_and_goes_with_the_run() {
    let folder = Folder::new("list");
    let path = folder.0.join(LIST);
    let mut list = List::at(path.clone()).unwrap();
    assert_eq!(folder.files(), [UNFINISHED]);
    list.write(&places()).unwrap();
    assert_eq!(folder.files(), [LIST]);
    let content: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let expected = json!({ "devices": [
        { "address": "127.0.0.1", "port": 47809, "instance": 10001 },
        { "address": "127.0.0.1", "port": 47811, "instance": 10002 },
    ]});
    assert_eq!(content, expected);
    assert_eq!(list.read().unwrap(), places());
    fs::write(&path, "{}").unwrap();
    assert!(list.read().is_err());
    drop(list);
    assert!(folder.files().is_empty());

    drop(List::at(path).unwrap());
    assert!(folder.files().is_empty(), "a run that ended before it");
}

#[test]
fn a_file_that_is_there_already_is_named_and_left_alone() {
    let folder = Folder::new("taken-list");
    for name in [LIST, UNFINISHED] {
        fs::write(folder.0.join(name), "another run's").unwrap();
        let error = List::at(folder.0.join(LIST)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert!(error.to_string().contains(&format!("{name}\"")), "{error}");
        assert_eq!(folder.files(), [name]);
        let left = fs::read_to_string(folder.0.join(name)).unwrap();
        assert_eq!(left, "another run's");
        fs::remove_file(folder.0.join(name)).unwrap();
    }
}

/// Each has the list for a moment, again and again, and nobody waits for the other.
#[test]
fn of_two_runs_that_begin_together_one_gets_the_list() {
    let folder = Folder::new("two-lists");
    let (is_taken, begin) = (AtomicBool::new(false), Instant::now());
    let runs = || {
        let mut had = 0;
        while had < 500 {
            assert!(begin.elapsed() < Duration::from_secs(20), "no list is free");
            match List::at(folder.0.join(LIST)) {
                Ok(mut list) => {
                    assert!(!is_taken.swap(true, Ordering::SeqCst), "both have it");
                    list.write(&places()).unwrap();
                    // As a run does. The other one can only slip in while the list is there.
                    std::thread::sleep(Duration::from_micros(100));
                    is_taken.store(false, Ordering::SeqCst);
                    had += 1;
                }
                Err(error) => assert_eq!(error.kind(), ErrorKind::AlreadyExists),
            }
        }
    };
    std::thread::scope(|scope| {
        scope.spawn(runs);
        scope.spawn(runs);
    });
    assert!(folder.files().is_empty());
}

#[test]
fn a_folder_that_is_missing_or_goes_before_the_list_is_written_is_an_error() {
    let folder = Folder::new("list-without-folder");
    let missing = List::at(folder.0.join("missing").join(LIST)).unwrap_err();
    assert_eq!(missing.kind(), ErrorKind::NotFound);
    let mut list = List::at(folder.0.join(LIST)).unwrap();
    fs::remove_dir_all(&folder.0).unwrap();
    let gone = list.write(&places()).unwrap_err();
    assert_eq!(gone.kind(), ErrorKind::NotFound);
}
