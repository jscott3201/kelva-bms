//! The `kelva` binary as a person or a script runs it: arguments in, stdout, stderr and exit code
//! out.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::collections::HashSet;
use std::ffi::OsStr;
use std::process::{Command, Output};

use kelva_base::id::{EntityId, EntityKind};

fn kelva<A: AsRef<OsStr>>(args: &[A]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kelva"))
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

/// The id in the one-line document that a successful `kelva id new` prints.
fn minted(output: &Output) -> EntityId {
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(text(&output.stderr), "");
    text(&output.stdout)
        .strip_prefix(r#"{"id":""#)
        .and_then(|rest| rest.strip_suffix("\"}\n"))
        .unwrap()
        .parse()
        .unwrap()
}

/// Checks that the run failed as an error, printed no document, and returns what it said.
fn refused(output: &Output) -> &str {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(text(&output.stdout), "");
    text(&output.stderr)
}

fn assert_lists_every_prefix(message: &str) {
    for kind in EntityKind::ALL {
        let row = format!("\n  {}  {}", kind.prefix(), kind.name());
        assert!(message.contains(&row), "{row:?} is missing from {message}");
    }
}

#[test]
fn every_registered_prefix_mints_an_id_of_its_kind() {
    for kind in EntityKind::ALL {
        assert_eq!(minted(&kelva(&["id", "new", kind.prefix()])).kind(), *kind);
    }
}

#[test]
fn repeated_runs_never_print_the_same_id() {
    let ids: HashSet<_> = (0..20)
        .map(|_| minted(&kelva(&["id", "new", "eq"])))
        .collect();
    assert_eq!(ids.len(), 20);
}

#[test]
fn an_unknown_prefix_fails_and_lists_the_valid_ones() {
    for prefix in ["zz", "EQ", "eq_", "equipment", ""] {
        let output = kelva(&["id", "new", prefix]);
        let message = refused(&output);
        assert!(
            message.starts_with(&format!("kelva: unknown prefix {prefix:?}\n")),
            "{message}"
        );
        assert_lists_every_prefix(message);
    }
}

#[test]
fn a_missing_prefix_fails_and_lists_the_valid_ones() {
    let output = kelva(&["id", "new"]);
    assert_lists_every_prefix(refused(&output));
}

#[test]
fn an_unknown_command_or_an_extra_argument_is_refused() {
    for args in [
        &["id"][..],
        &["id", "list"],
        &["id", "new", "eq", "eq"],
        &["site"],
        &[""],
    ] {
        let output = kelva(args);
        assert!(
            refused(&output).starts_with("kelva: unknown command "),
            "{args:?}"
        );
    }
}

#[test]
fn a_refused_argument_reaches_the_terminal_without_its_control_characters() {
    for args in [&["id", "new", "\u{1b}[2J"][..], &["\u{1b}[2J"]] {
        let output = kelva(args);
        assert!(!refused(&output).contains('\u{1b}'), "{args:?}");
    }
}

#[cfg(unix)]
#[test]
fn an_argument_that_is_not_utf_8_is_refused() {
    use std::os::unix::ffi::OsStrExt;

    let output = kelva(&[
        OsStr::new("id"),
        OsStr::new("new"),
        OsStr::from_bytes(b"e\xff"),
    ]);
    assert!(refused(&output).starts_with("kelva: unknown prefix "));
}

#[cfg(unix)]
#[test]
fn an_id_that_cannot_be_printed_is_an_error() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = Command::new(env!("CARGO_BIN_EXE_kelva"))
        .args(["id", "new", "eq"])
        .stdout(writer)
        .output()
        .unwrap();
    assert!(
        refused(&output).starts_with("kelva: cannot write: "),
        "{output:?}"
    );
}

#[test]
fn help_shows_the_command_and_the_prefixes() {
    for args in [&[][..], &["--help"], &["-h"]] {
        let output = kelva::<&str>(args);
        assert_eq!(output.status.code(), Some(0));
        let help = text(&output.stdout);
        assert!(help.contains("kelva id new <prefix>"), "{help}");
        assert_lists_every_prefix(help);
    }
}

#[test]
fn version_prints_the_tool_and_its_version() {
    let expected = concat!("kelva ", env!("CARGO_PKG_VERSION"), "\n");
    for flag in ["--version", "-V"] {
        assert_eq!(text(&kelva(&[flag]).stdout), expected);
    }
}
