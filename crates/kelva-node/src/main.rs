//! The Kelva site node binary.
//!
//! Today it checks a configuration file and reports its version. It cannot run a node yet: starting the
//! parts of one comes next (AIO-451).

use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

use kelva_node::configuration::{self, Configuration};

const USAGE: &str = "Usage:
  kelva-node --check <file>   Check a configuration file and say everything that is wrong with it
  kelva-node --help
  kelva-node --version

--check opens no store and no network. It ends with 0 when the file is accepted, with 1 when it is
refused, and with 2 when there was no file to check.";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let (code, message) = match run(&args) {
        Ok(output) => match writeln!(io::stdout(), "{output}") {
            Ok(()) => return ExitCode::SUCCESS,
            Err(error) => (2, format!("cannot write: {error}")),
        },
        Err(refusal) => refusal,
    };
    // With stderr gone too, the exit code is all that is left to say it with.
    let _ = writeln!(io::stderr(), "kelva-node: {message}");
    ExitCode::from(code)
}

/// Does what the arguments ask for. Gives what goes to stdout, or the exit code and the text for stderr.
fn run(args: &[OsString]) -> Result<String, (u8, String)> {
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    // An argument that is not UTF-8 is none of the names below. It can be the path of a file.
    let names: Vec<&str> = args.iter().map(|arg| arg.to_str().unwrap_or("")).collect();
    let error = match names.as_slice() {
        ["--help" | "-h"] => return Ok(format!("kelva-node {VERSION}\n\n{USAGE}")),
        ["--version" | "-V"] => return Ok(format!("kelva-node {VERSION}")),
        ["--check", _] => return check(Path::new(&args[1])),
        ["--check"] => "`--check` needs the path of a configuration file".to_owned(),
        ["--check", ..] => "`--check` takes one file".to_owned(),
        [] => "this build cannot run a node yet; `kelva-node --check <file>` checks its \
               configuration file"
            .to_owned(),
        // Debug form, here and for the path below: either may hold terminal control characters.
        _ => format!("unknown arguments {args:?}; try --help"),
    };
    Err((2, error))
}

/// Checks the file at `path`. It is a shell around [`configuration::check`], which the start of the node
/// calls as well, and it opens nothing but the file.
fn check(path: &Path) -> Result<String, (u8, String)> {
    let file = configuration::read_file(path)
        .map_err(|error| (2, format!("cannot check {path:?}: {error}")))?;
    let configuration = configuration::check(&file).map_err(|refused| {
        let again =
            "A check that needs a refused value has not run. Correct these and check again.";
        (1, format!("{path:?} is refused.\n{refused}\n{again}"))
    })?;
    Ok(format!(
        "{path:?} is accepted.\n{}",
        summary(&configuration)
    ))
}

/// What a person has to know of a file that is accepted.
fn summary(configuration: &Configuration) -> String {
    let mut text = match &configuration.level_table().confirmation {
        Some(confirmation) => {
            let by = confirmation.by.as_str();
            format!("The level table is confirmed by {by:?}.")
        }
        None => "The level table is NOT CONFIRMED. The node may start, and every write will be \
                 refused."
            .to_owned(),
    };
    text.push_str(
        "\nNot checked yet: the rules of the level table, such as the order of its priorities.\
         \nDefaults applied, because the file does not set them:",
    );
    for default in configuration.defaults() {
        // Writing to a string cannot fail.
        let _ = write!(text, "\n  {} = {:?}", default.place, default.value);
    }
    if configuration.defaults().is_empty() {
        text.push_str(" none");
    }
    let limits = configuration.network().limits;
    let _ = write!(
        text,
        "\nFixed in this build: the node asks for every point each {} s, an answer may take {} s, and the \
         rule runs each {} s.",
        limits.poll_interval.as_secs_f64(),
        limits.request_timeout.as_secs_f64(),
        configuration.rule().period().seconds(),
    );
    text
}
