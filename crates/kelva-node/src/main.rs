//! The Kelva site node binary.
//!
//! It runs the node that a configuration file describes, or checks the file. It is a thin shell around
//! [`kelva_node::node`]: the [signals](run), the [log] and the name of the machine's [boot](boot) are here, and the
//! parts of the node and their order are there.

#[cfg(not(panic = "unwind"))]
compile_error!("this build aborts on a panic. The library beside it says why no node may do that");

mod boot;
mod log;
mod run;
mod runtimes;

use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

use kelva_base::time_zone::{SystemZones, ZoneName};
use kelva_node::configuration::{self, Configuration};
use kelva_node::look_ahead::{Outlook, look_ahead};

const USAGE: &str = "Usage:
  kelva-node --config <file>  Run the node that a configuration file describes
  kelva-node --check <file>   Check a configuration file, and say what a start with it would change
  kelva-node --help
  kelva-node --version

--config runs until SIGTERM, SIGINT or SIGHUP. The node then releases every value that it holds on a
device. That takes half a second for each value when the device answers, and about 4 minutes at most.
A second SIGTERM or SIGINT, more than a second after the first signal, ends the node at once. The log
goes to stderr. The node ends with 0 when you stopped it and no value is left on the equipment, with 2
when there was no file to read, and with 1 in every other case but one. Do not run it as root.

It ends with 3 when it cannot go on, because a part of it has failed, or when a stop does not come to its
end. Every value stays on the equipment then, and nobody ends it in time, so start the node again at
once. On Linux it goes on with these values. After a restart of the machine, and on every other system,
it releases them.

--check changes nothing that is stored and opens no network, so you can run it beside a node that runs. It
reads the time zone files of the machine and the store that the file names, so run it on the machine that
the node is for, as the user that runs the node or as root. It ends with 0 when the file is accepted, with 1
when the file is refused or a start with it would be, and with 2 when there was no file to check. When it
could not look into the store, it says so and why, and ends with 0. It reads only the site in the store.";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if let [name, file] = args.as_slice()
        && name == "--config"
    {
        return match start(Path::new(file)) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(refusal) => refuse(refusal),
        };
    }
    let (code, message) = match run(&args) {
        Ok(output) => match writeln!(io::stdout(), "{output}") {
            Ok(()) => return ExitCode::SUCCESS,
            Err(error) => (2, format!("cannot write: {error}")),
        },
        Err(refusal) => refusal,
    };
    refuse((code, message))
}

/// Says why there is nothing to do.
fn refuse((code, message): (u8, String)) -> ExitCode {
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
        ["--config"] => "`--config` needs the path of a configuration file".to_owned(),
        ["--config", ..] => "`--config` takes one file".to_owned(),
        [] => "what should it do? `kelva-node --config <file>` runs a node; try --help".to_owned(),
        // Debug form, here and for the path below: either may hold terminal control characters.
        _ => format!("unknown arguments {args:?}; try --help"),
    };
    Err((2, error))
}

/// Runs the node of the file at `path`. Gives whether somebody stopped it, and it left nothing behind.
fn start(path: &Path) -> Result<bool, (u8, String)> {
    // It listens to a whole building and needs nothing that only root may do.
    if rustix::process::geteuid().is_root() {
        let error = "it does not run as root; start it as a user of its own";
        return Err((1, error.to_owned()));
    }
    let configuration = read(path)?;
    run::run(path, configuration).map_err(|error| (1, error))
}

/// Checks the file at `path`, and says what a start would do with it. It changes nothing that is stored.
fn check(path: &Path) -> Result<String, (u8, String)> {
    let configuration = read(path)?;
    let outlook = look_ahead(&configuration);
    if let Outlook::Refused(why) = &outlook {
        let error =
            format!("{path:?} has no mistake, but a start with it would be refused.\n{why}");
        return Err((1, error));
    }
    Ok(format!(
        "{path:?} is accepted.\n{}\n{outlook}",
        summary(&configuration, &outlook)
    ))
}

/// Reads and checks the file at `path`. There is one check, so a node never starts from a file that `--check`
/// refuses. The zone data of the site's time zone is chosen here, once: an upgrade of the operating system before the start
/// makes no other choice.
fn read(path: &Path) -> Result<Configuration, (u8, String)> {
    let file = configuration::read_file(path)
        .map_err(|error| (2, format!("cannot read {path:?}: {error}")))?;
    configuration::check(&file, &SystemZones::installed()).map_err(|refused| {
        let again =
            "A check that needs a refused value has not run. Correct these and check again.";
        (1, format!("{path:?} is refused.\n{refused}\n{again}"))
    })
}

/// What a person has to know of a file that is accepted.
fn summary(configuration: &Configuration, outlook: &Outlook) -> String {
    let mut text = match configuration.level_table().confirmation() {
        // Not by whom: what the check prints can end up in a log.
        Some(_) => "The level table is confirmed.".to_owned(),
        None => "The level table is NOT CONFIRMED. The node may start, and every write will be \
                 refused."
            .to_owned(),
    };
    text.push_str("\nDefaults applied, because the file does not set them:");
    let mut is_none = true;
    for default in configuration.defaults() {
        let unless = match outlook {
            _ if default.place.key != "site.time_zone" => "",
            Outlook::Takes(takes) if *takes.zone().name() == ZoneName::utc() => "",
            // The site has its zone from the store, so no default applies.
            Outlook::Takes(_) => continue,
            _ => ", unless the store has one",
        };
        is_none = false;
        // Writing to a string cannot fail.
        let _ = write!(text, "\n  {} = {}{unless}", default.place, default.value);
    }
    if is_none {
        text.push_str(" none");
    }
    let limits = configuration.site().network().limits;
    let _ = write!(
        text,
        "\nFixed in this build: the node asks for every point each {} s, an answer may take {} s, and the \
         rule runs each {} s.",
        limits.poll_interval.as_secs_f64(),
        limits.request_timeout.as_secs_f64(),
        configuration.site().rule().period().seconds(),
    );
    text
}
