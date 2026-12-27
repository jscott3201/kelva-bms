//! `kelva`, the command line tool for a person, a script or an agent working on a site.
//!
//! It is a client of the node's public API, plus offline commands that work on files. It never
//! opens the node store, and it is not the tool for the box the node runs on: that is
//! `kelva-node`. Today it has one command, `kelva id new`, which is offline.
//!
//! Output follows the tool's one rule (`docs/design/engineering-commissioning.md`): a JSON
//! document on stdout, text for a person on stderr, and exit code 0 (yes), 1 (no: findings or a
//! refusal) or 2 (error). `--help` and `--version` print text on stdout.

use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::process::ExitCode;

use kelva_base::clock::Clock;
use kelva_base::id::{EntityId, EntityKind};

fn main() -> ExitCode {
    // An argument that is not UTF-8 matches nothing below, and is refused like any other.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let printed = run(&args).and_then(|output| {
        writeln!(io::stdout(), "{output}").map_err(|error| format!("cannot write: {error}"))
    });
    match printed {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            // With stderr gone too, the exit code is all that is left to say it with.
            let _ = writeln!(io::stderr(), "kelva: {message}");
            ExitCode::from(2)
        }
    }
}

/// Runs one command. Returns what goes to stdout, or the error for stderr.
fn run(args: &[&str]) -> Result<String, String> {
    match args {
        [] | ["--help" | "-h"] => Ok(format!(
            "kelva {version}\n\n\
             Usage:\n  \
             kelva id new <prefix>   Print a new id for an entity of that kind\n  \
             kelva --help\n  \
             kelva --version\n\n{prefixes}",
            version = env!("CARGO_PKG_VERSION"),
            prefixes = prefixes(),
        )),
        ["--version" | "-V"] => Ok(format!("kelva {}", env!("CARGO_PKG_VERSION"))),
        ["id", "new"] => Err(format!("`kelva id new` needs a prefix\n\n{}", prefixes())),
        ["id", "new", prefix] => new_id(prefix),
        // Debug form: an argument may hold terminal control characters.
        _ => Err(format!("unknown command {:?}; try --help", args.join(" "))),
    }
}

/// Mints an id from this machine's clock and random source.
fn new_id(prefix: &str) -> Result<String, String> {
    let kind = EntityKind::from_prefix(prefix)
        .ok_or_else(|| format!("unknown prefix {prefix:?}\n\n{}", prefixes()))?;
    let mut random = [0; 10];
    getrandom::fill(&mut random).map_err(|error| format!("no random source: {error}"))?;
    #[expect(
        clippy::disallowed_methods,
        reason = "the tool makes the production clock here, once, and nothing else needs it"
    )]
    let id = EntityId::mint(kind, Clock::system().now().civil(), random)
        .map_err(|error| error.to_string())?;
    // An id is lower-case letters, digits and `_`, so it needs no escaping.
    Ok(format!(r#"{{"id":"{id}"}}"#))
}

/// The register as a list, one prefix on a line.
fn prefixes() -> String {
    let mut list = String::from("Prefixes:");
    for kind in EntityKind::ALL {
        let _ = write!(list, "\n  {}  {}", kind.prefix(), kind.name());
    }
    list
}
