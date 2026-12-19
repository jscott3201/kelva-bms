//! The Kelva site node binary.
//!
//! Today it only reports its version. The checked configuration file and the services arrive with
//! the thin-slice issues.

use std::process::ExitCode;

/// The node's version, from the workspace manifest.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the command line asked for.
#[derive(Debug, PartialEq, Eq)]
enum Request {
    /// Print the version and exit.
    Version,
    /// Print the usage text and exit.
    Help,
    /// An argument the node does not know.
    Unknown(String),
}

/// Reads the first argument after the program name. No argument means help.
fn parse(mut args: impl Iterator<Item = String>) -> Request {
    match args.next().as_deref() {
        Some("--version" | "-V") => Request::Version,
        None | Some("--help" | "-h") => Request::Help,
        Some(other) => Request::Unknown(other.to_owned()),
    }
}

#[allow(clippy::print_stdout, clippy::print_stderr)]
fn main() -> ExitCode {
    match parse(std::env::args().skip(1)) {
        Request::Version => {
            println!("kelva-node {VERSION}");
            ExitCode::SUCCESS
        }
        Request::Help => {
            println!("kelva-node {VERSION}\n\nUsage: kelva-node [--version | --help]");
            ExitCode::SUCCESS
        }
        Request::Unknown(arg) => {
            eprintln!("kelva-node: unknown argument `{arg}`; try --help");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, parse};

    fn request(args: &[&str]) -> Request {
        parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn version_flags_ask_for_the_version() {
        assert_eq!(request(&["--version"]), Request::Version);
        assert_eq!(request(&["-V"]), Request::Version);
    }

    #[test]
    fn no_argument_asks_for_help() {
        assert_eq!(request(&[]), Request::Help);
        assert_eq!(request(&["--help"]), Request::Help);
    }

    #[test]
    fn an_unknown_argument_is_refused_by_name() {
        assert_eq!(
            request(&["--serve"]),
            Request::Unknown("--serve".to_owned())
        );
    }
}
