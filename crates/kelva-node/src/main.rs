//! The Kelva site node binary.
//!
//! Today it checks a configuration file and reports its version. It cannot run a node yet: starting the
//! parts of one comes next (AIO-451).

mod check_command;

use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "Usage:
  kelva-node --check <file>   Check a configuration file and say everything that is wrong with it
  kelva-node --help
  kelva-node --version

--check opens no store and no network. It prints text on stderr and one JSON document on stdout, and
ends with 0 when the file is accepted, 1 when it is refused, and 2 when there was no file to check.";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let (code, output) = run(&args);
    // With stderr gone, the exit code is all that is left to say it with.
    if let Err(error) = output.map_or(Ok(()), |output| writeln!(io::stdout(), "{output}")) {
        say(&format!("kelva-node: cannot write: {error}"));
        return ExitCode::from(2);
    }
    ExitCode::from(code)
}

/// Does what the arguments ask for. Returns the exit code and what goes to stdout.
fn run(args: &[OsString]) -> (u8, Option<String>) {
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    // An argument that is not UTF-8 is none of the names below. It can be the path of a file.
    let names: Vec<&str> = args.iter().map(|arg| arg.to_str().unwrap_or("")).collect();
    let error = match names.as_slice() {
        ["--help" | "-h"] => return (0, Some(format!("kelva-node {VERSION}\n\n{USAGE}"))),
        ["--version" | "-V"] => return (0, Some(format!("kelva-node {VERSION}"))),
        ["--check", _] => {
            let answer = check_command::run(Path::new(&args[1]));
            say(&answer.text);
            let document = answer.document.map(|document| document.to_string());
            return (answer.code, document);
        }
        ["--check"] => "`--check` needs the path of a configuration file".to_owned(),
        ["--check", ..] => "`--check` takes one file".to_owned(),
        [] => "this build cannot run a node yet; `kelva-node --check <file>` checks its \
               configuration file"
            .to_owned(),
        // Debug form: an argument may hold terminal control characters.
        _ => format!("unknown arguments {args:?}; try --help"),
    };
    say(&format!("kelva-node: {error}"));
    (2, None)
}

/// Writes a line for a person.
fn say(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}
