//! What the program takes on its command line.

use std::ffi::OsString;
use std::fmt;
use std::str::FromStr;

use crate::echo::echo;

/// The UDP port when the command line names none. One above BACnet/IP's own port, so that the device
/// never takes the port of a BACnet tool on the same machine.
pub const DEFAULT_PORT: u16 = 47809;

/// The device instance when the command line names none.
pub const DEFAULT_INSTANCE: u32 = 1001;

/// The largest instance a BACnet device can have.
pub const MAX_INSTANCE: u32 = 4_194_302;

const PORT: &str = "--port";
const INSTANCE: &str = "--instance";

/// What the person asked for.
#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    /// Run the device with these settings.
    Run(Settings),
    /// Print how to use the program, and run nothing.
    Help,
}

/// How the device runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The UDP port on 127.0.0.1. 0 takes a free one.
    pub port: u16,
    /// The device instance, at most [`MAX_INSTANCE`].
    pub instance: u32,
}

/// Why the command line was refused. Each says what to write instead.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// An argument is not UTF-8 text.
    NotText,
    /// An argument is no option of this program. It holds the argument, made safe to print.
    Unknown(String),
    /// An option came without its value.
    Missing(&'static str),
    /// An option came twice.
    Twice(&'static str),
    /// The value of `--port`, made safe to print, is no port.
    Port(String),
    /// The value of `--instance`, made safe to print, is no device instance.
    Instance(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotText => f.write_str("an argument is not UTF-8 text"),
            Self::Unknown(argument) => write!(f, "{argument} is not an option of this program"),
            Self::Missing(option) => write!(f, "{option} needs a value"),
            Self::Twice(option) => write!(f, "{option} is given twice"),
            Self::Port(value) => {
                write!(
                    f,
                    "{PORT} takes a whole number from 0 to 65535, not {value}"
                )
            }
            Self::Instance(value) => write!(
                f,
                "{INSTANCE} takes a whole number from 0 to {MAX_INSTANCE}, not {value}"
            ),
        }
    }
}

/// How to use the program, for `--help`.
pub const USAGE: &str = "\
Usage: kelva-bench-device [--port <port>] [--instance <instance>]

Runs the simulated BACnet device of the Kelva bench: one supply fan controller. It is for tests
and the guide. It binds 127.0.0.1 and answers only what this machine sends there.

  --port <port>          UDP port on 127.0.0.1, from 0 to 65535. 0 takes a free one.
                         Default: 47809
  --instance <instance>  Device instance, from 0 to 4194302. Default: 1001
  -h, --help             Print this and exit

Ctrl+C or SIGTERM stops the device. A second one, a second or more later, ends the program at
once.

Exit codes: 0 after a stop that was asked for, 1 when the device does not start, fails or ends
by itself, or a second signal ends the program, 2 when the command line is wrong.
";

/// Reads the command line, without the program's own name. `--port 1` and `--port=1` are the same.
///
/// # Errors
///
/// The first argument that is refused, in the order given.
pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Asked, Refused> {
    let mut arguments = arguments.into_iter();
    let (mut port, mut instance) = (None, None);
    while let Some(argument) = arguments.next() {
        let argument = argument.into_string().map_err(|_| Refused::NotText)?;
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_owned())),
            _ => (argument.as_str(), None),
        };
        match name {
            "--help" | "-h" if inline.is_none() => return Ok(Asked::Help),
            PORT => {
                let value = value_of(PORT, inline, &mut arguments)?;
                let parsed = whole(&value).ok_or_else(|| Refused::Port(echo(&value)))?;
                once(&mut port, PORT, parsed)?;
            }
            INSTANCE => {
                let value = value_of(INSTANCE, inline, &mut arguments)?;
                let parsed = whole(&value).filter(|it| *it <= MAX_INSTANCE);
                let parsed = parsed.ok_or_else(|| Refused::Instance(echo(&value)))?;
                once(&mut instance, INSTANCE, parsed)?;
            }
            _ => return Err(Refused::Unknown(echo(&argument))),
        }
    }
    Ok(Asked::Run(Settings {
        port: port.unwrap_or(DEFAULT_PORT),
        instance: instance.unwrap_or(DEFAULT_INSTANCE),
    }))
}

/// The value of `option`: after its `=`, or the next argument.
fn value_of(
    option: &'static str,
    inline: Option<String>,
    rest: &mut impl Iterator<Item = OsString>,
) -> Result<String, Refused> {
    match inline {
        Some(value) => Ok(value),
        None => match rest.next() {
            Some(value) => value.into_string().map_err(|_| Refused::NotText),
            None => Err(Refused::Missing(option)),
        },
    }
}

/// `value` as a whole number, written in the digits 0 to 9 alone: no sign, no space.
fn whole<T: FromStr>(value: &str) -> Option<T> {
    let digits = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| value.parse().ok()).flatten()
}

fn once<T>(slot: &mut Option<T>, option: &'static str, value: T) -> Result<(), Refused> {
    match slot.replace(value) {
        Some(_) => Err(Refused::Twice(option)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use super::*;

    fn parsed(arguments: &[&str]) -> Result<Asked, Refused> {
        parse(arguments.iter().map(OsString::from))
    }

    fn settings(port: u16, instance: u32) -> Result<Asked, Refused> {
        Ok(Asked::Run(Settings { port, instance }))
    }

    #[test]
    fn nothing_given_runs_the_device_of_the_shipped_file() {
        assert_eq!(parsed(&[]), settings(47809, 1001));
    }

    #[test]
    fn a_port_and_an_instance_can_be_given_in_either_order_and_form() {
        let expected = settings(47900, 77);
        assert_eq!(parsed(&["--port", "47900", "--instance", "77"]), expected);
        assert_eq!(parsed(&["--instance=77", "--port=47900"]), expected);
        assert_eq!(parsed(&["--port", "0"]), settings(0, 1001));
        assert_eq!(
            parsed(&["--instance", "4194302"]),
            settings(47809, 4_194_302)
        );
    }

    #[test]
    fn help_runs_nothing() {
        assert_eq!(parsed(&["--help"]), Ok(Asked::Help));
        assert_eq!(parsed(&["-h", "--port", "nonsense"]), Ok(Asked::Help));
    }

    /// Each refusal names what was wrong, and what was given only as far as it is safe to print.
    #[test]
    fn a_wrong_command_line_is_refused_with_what_was_wrong() {
        let cases: [(&[&str], Refused); 16] = [
            (&["--port"], Refused::Missing(PORT)),
            (&["--instance"], Refused::Missing(INSTANCE)),
            (&["--port", "65536"], Refused::Port("\"65536\"".into())),
            (&["--port", "-1"], Refused::Port("\"-1\"".into())),
            (&["--port", ""], Refused::Port("\"\"".into())),
            (&["--port", " 47809"], Refused::Port("\" 47809\"".into())),
            (&["--port", "+47809"], Refused::Port("\"+47809\"".into())),
            (&["--port=+0"], Refused::Port("\"+0\"".into())),
            (&["--port=x"], Refused::Port("\"x\"".into())),
            (
                &["--instance", "4194303"],
                Refused::Instance("\"4194303\"".into()),
            ),
            (&["--instance", "1.5"], Refused::Instance("\"1.5\"".into())),
            (
                &["--instance", "+1001"],
                Refused::Instance("\"+1001\"".into()),
            ),
            (&["--port", "1", "--port", "2"], Refused::Twice(PORT)),
            (
                &["--address", "10.0.0.5:47808"],
                Refused::Unknown("\"--address\"".into()),
            ),
            (&["127.0.0.1"], Refused::Unknown("\"127.0.0.1\"".into())),
            (&["--help=yes"], Refused::Unknown("\"--help=yes\"".into())),
        ];
        for (arguments, refused) in cases {
            assert_eq!(parsed(arguments), Err(refused), "{arguments:?}");
        }
    }

    #[test]
    fn a_terminal_control_sequence_in_an_argument_is_not_printed_as_it_is() {
        let refused = parsed(&["\u{1b}[2J"]).unwrap_err();
        let text = refused.to_string();
        assert!(!text.contains('\u{1b}'), "{text}");
        assert!(text.contains("\\u{1b}[2J"), "{text}");
    }

    /// The node's configuration file for this device, which the guide tells a person to copy.
    const SHIPPED_FILE: &str = include_str!("../../../node.toml");

    /// Every `key = value` of the shipped file, with the table it is in.
    fn shipped_fields() -> Vec<(&'static str, &'static str, &'static str)> {
        let mut table = "";
        let mut fields = Vec::new();
        for line in SHIPPED_FILE.lines().map(str::trim) {
            if line.starts_with('[') {
                table = line;
            } else if let Some((key, value)) = line.split_once(" = ") {
                fields.push((table, key, value));
            }
        }
        fields
    }

    fn shipped(table: &str, key: &str) -> &'static str {
        let fields = shipped_fields();
        let found = fields
            .iter()
            .find(|field| (field.0, field.1) == (table, key));
        found.map_or_else(
            || panic!("the shipped file has no {key} in {table}"),
            |it| it.2,
        )
    }

    #[test]
    fn the_shipped_file_names_the_device_that_runs_without_options() {
        let device = format!("\"127.0.0.1:{DEFAULT_PORT}\"");
        assert_eq!(shipped("[device]", "address"), device);
        assert_eq!(
            shipped("[device]", "instance"),
            DEFAULT_INSTANCE.to_string()
        );
        let node = shipped("[network]", "port");
        assert_ne!(
            node,
            DEFAULT_PORT.to_string(),
            "the node needs a port of its own"
        );
    }

    /// The node that runs from the shipped file reaches this machine alone, and writes nothing
    /// until a person has confirmed the level table.
    #[test]
    fn the_shipped_file_points_the_node_at_loopback_only_and_is_not_confirmed() {
        let addresses = ["interface", "broadcast", "address"];
        let fields = shipped_fields();
        let mut found = fields.iter().filter(|field| addresses.contains(&field.1));
        let all_loopback = found.all(|field| field.2.starts_with("\"127.0.0.1"));
        assert!(all_loopback, "{fields:?}");
        assert_eq!(
            fields.iter().filter(|f| addresses.contains(&f.1)).count(),
            4
        );
        assert_eq!(shipped("[level_table]", "confirmed"), "false");
        assert!(!SHIPPED_FILE.contains("confirmed_by"));
    }

    /// The store is the node's own state: a folder that every user of the machine may write, such
    /// as the temporary one, would let another user put a store of their own in its place.
    #[test]
    fn the_shipped_file_puts_the_store_in_no_folder_that_other_users_share() {
        let store = shipped("[store]", "path");
        assert!(store.starts_with("\"/"), "an absolute path: {store}");
        for shared in ["\"/tmp/", "\"/var/tmp/", "\"/dev/shm/", "\"/private/tmp/"] {
            assert!(!store.starts_with(shared), "{store}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_argument_that_is_not_text_is_refused() {
        use std::os::unix::ffi::OsStringExt;
        let bytes = || OsString::from_vec(vec![0x2d, 0x2d, 0xff]);
        assert_eq!(parse([bytes()]), Err(Refused::NotText));
        let value = [OsString::from("--port"), bytes()];
        assert_eq!(parse(value), Err(Refused::NotText));
    }
}
