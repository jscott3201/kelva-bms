//! What is at the path of the file.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::Command;

use kelva_node::configuration::{MAX_BYTES, Unreadable, read_file};

use crate::fixture::Folder;

#[test]
fn a_file_is_read_whole_up_to_the_limit() {
    let folder = Folder::new();
    let path = folder.at("node.toml");
    for length in [0, 1, MAX_BYTES] {
        fs::write(&path, vec![b'#'; length]).unwrap();
        assert_eq!(read_file(&path).unwrap().len(), length);
    }
    std::os::unix::fs::symlink(&path, folder.at("link")).unwrap();
    assert_eq!(read_file(&folder.at("link")).unwrap().len(), MAX_BYTES);
    fs::write(&path, vec![b'#'; MAX_BYTES + 1]).unwrap();
    assert!(matches!(read_file(&path), Err(Unreadable::TooLarge)));
    // One that says it is a terabyte, and takes no room on the disk.
    let file = fs::File::create(&path).unwrap();
    file.set_len(1 << 40).unwrap();
    assert!(matches!(read_file(&path), Err(Unreadable::TooLarge)));
}

/// To open a pipe waits for somebody who writes to it, so this test would never end.
#[test]
fn what_is_no_file_is_refused_without_waiting() {
    let folder = Folder::new();
    assert!(matches!(read_file(&folder.0), Err(Unreadable::Folder)));
    let pipe = folder.at("pipe");
    let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());
    assert!(matches!(read_file(&pipe), Err(Unreadable::NotAFile)));
    let socket = folder.at("socket");
    let _listener = UnixListener::bind(&socket).unwrap();
    assert!(matches!(read_file(&socket), Err(Unreadable::NotAFile)));
    for device in ["/dev/zero", "/dev/null"] {
        let read = read_file(Path::new(device));
        assert!(matches!(read, Err(Unreadable::NotAFile)), "{device}");
    }
}

#[test]
fn a_path_that_leads_nowhere_is_an_error_of_the_system() {
    let folder = Folder::new();
    let Err(Unreadable::Io(error)) = read_file(&folder.at("none")) else {
        panic!("there is a file");
    };
    assert_eq!(error.kind(), ErrorKind::NotFound);
    let path = folder.at("loop");
    std::os::unix::fs::symlink(&path, &path).unwrap();
    assert!(matches!(read_file(&path), Err(Unreadable::Io(_))));
}
