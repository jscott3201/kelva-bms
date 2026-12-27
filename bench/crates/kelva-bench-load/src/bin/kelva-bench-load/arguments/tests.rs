//! What the command line takes and what it refuses.

use super::*;

fn asked(line: &str) -> Result<Asked, String> {
    parse(line.split_whitespace().map(OsString::from))
}

fn run(line: &str) -> Arguments {
    match asked(line) {
        Ok(Asked::Run(run)) => run,
        other => panic!("{line}: {other:?}"),
    }
}

#[test]
fn each_design_load_runs_on_loopback_and_every_option_is_taken_in_any_order() {
    for (load, devices) in [("edge", 100), ("industrial-pc", 500), ("server", 2000)] {
        let plain = Arguments {
            load,
            devices,
            length: Duration::from_secs(31 * 24 * 3600),
            seed: 0,
            mix: None,
            list: "kelva-bench-load.json".into(),
            address: Ipv4Addr::LOCALHOST,
            check: false,
        };
        assert_eq!(run(&format!("{load} --seed 0")), plain);
    }
    let all = "--seconds 2678400 --seed 4294967295 --mix a.json server --check --list b --address 10.0.0.7";
    let expected = Arguments {
        load: "server",
        devices: 2000,
        length: LONGEST_RUN,
        seed: u32::MAX,
        mix: Some("a.json".into()),
        list: "b".into(),
        address: Ipv4Addr::new(10, 0, 0, 7),
        check: true,
    };
    assert_eq!(run(all), expected);
    assert_eq!(run("edge --seconds 1").length, Duration::from_secs(1));
    assert_ne!(run("edge").seed, run("edge").seed, "one that nobody chose");
    for line in ["--help", "edge -h", "-h --nonsense"] {
        assert_eq!(asked(line), Ok(Asked::Help));
    }
}

#[test]
fn a_command_line_that_is_not_understood_is_refused_with_the_reason() {
    let seconds = "--seconds takes a whole number from 1 to 2678400";
    let seed = "--seed takes a whole number from 0 to 4294967295";
    let address = "--address takes an IPv4 address of this machine";
    for (line, why) in [
        (
            "",
            "a design load is missing: edge, industrial-pc or server",
        ),
        (
            "--seed 7",
            "a design load is missing: edge, industrial-pc or server",
        ),
        ("Edge", "\"Edge\" is no design load and no option"),
        ("edge --sed 7", "\"--sed\" is no design load and no option"),
        (
            "edge \u{1b}[2J",
            "\"\\u{1b}[2J\" is no design load and no option",
        ),
        ("edge server", "server is one too many"),
        ("edge --seed 1 --seed 1", "--seed is one too many"),
        ("edge --list a --list b", "--list is one too many"),
        ("edge --seconds", "--seconds needs a value"),
        ("edge --mix", "--mix needs a value"),
        ("edge --seconds 0", seconds),
        ("edge --seconds 2678401", seconds),
        ("edge --seconds +1", seconds),
        ("edge --seconds 1.5", seconds),
        ("edge --seed -1", seed),
        ("edge --seed 4294967296", seed),
        ("edge --address localhost", address),
        ("edge --address ::1", address),
        ("edge --address 0.0.0.0", address),
        ("edge --address 255.255.255.255", address),
        ("edge --address 224.0.0.1", address),
    ] {
        assert_eq!(asked(line), Err(why.to_owned()), "{line}");
    }
    let long = "x".repeat(1000);
    let shown = format!("\"{}\" is no design load and no option", "x".repeat(40));
    assert_eq!(asked(&long), Err(shown));
}
