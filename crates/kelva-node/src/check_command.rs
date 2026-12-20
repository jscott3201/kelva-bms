//! `kelva-node --check <file>`: the check of the configuration file for a person and for a script.
//!
//! It is a shell around [`configuration::check`], which the start of the node calls as well. It opens the
//! file and nothing else. Output follows the rule of the `kelva` tool: text for a person on stderr, one JSON
//! document on stdout, and exit code 0 (the file is taken), 1 (it is refused) or 2 (there was no file to
//! check).

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use kelva_drivers::bacnet::Limits;
use kelva_node::configuration::{self, Configuration, Place, Refused};
use serde_json::{Value, json};

/// What the command says, and how it ends.
#[derive(Debug)]
pub struct Answer {
    /// The text for a person.
    pub text: String,
    /// The document for a script. There is none without a file to check.
    pub document: Option<Value>,
    /// The exit code.
    pub code: u8,
}

/// Checks the file at `path`.
pub fn run(path: &Path) -> Answer {
    // Debug form: a path may hold terminal control characters.
    let file = match configuration::read_file(path) {
        Ok(file) => file,
        Err(error) => {
            return Answer {
                text: format!("kelva-node: cannot check {path:?}: {error}"),
                document: None,
                code: 2,
            };
        }
    };
    match configuration::check(&file) {
        Ok(configuration) => accepted(path, &configuration),
        Err(refused) => self::refused(path, &refused),
    }
}

fn refused(path: &Path, refused: &Refused) -> Answer {
    let findings: Vec<Value> = refused
        .findings
        .iter()
        .map(|finding| {
            json!({
                "line": finding.place.line,
                "key": finding.place.key,
                "pass": finding.pass.code(),
                "code": finding.problem.code(),
                "problem": finding.problem.to_string(),
            })
        })
        .collect();
    Answer {
        text: format!(
            "kelva-node: {path:?} is refused.\n{refused}\n\
             A check that needs a refused value has not run, so run this again after you correct them."
        ),
        document: Some(json!({
            "accepted": false,
            "findings": findings,
            "more": refused.more,
        })),
        code: 1,
    }
}

fn accepted(path: &Path, configuration: &Configuration) -> Answer {
    let table = configuration.level_table();
    let mut text = format!(
        "kelva-node: {path:?} is accepted. Points: {}, of which {} may be commanded.\n",
        configuration.points().len(),
        configuration.allow_list().len(),
    );
    text.push_str(&match &table.confirmation {
        Some(confirmation) => format!(
            "The level table is confirmed by {:?}.\n",
            confirmation.by.as_str()
        ),
        None => "The level table is NOT CONFIRMED. The node may start, and every write will be \
                 refused.\n"
            .to_owned(),
    });
    text.push_str(
        "Not checked yet: the rules of the level table, such as the order of its priorities.\n",
    );
    for same in configuration.same_names() {
        // Writing to a string cannot fail, here and below.
        let _ = writeln!(
            text,
            "{}: the point in line {} has the same name. That is allowed.",
            same.place, same.first
        );
    }
    text.push_str("Defaults applied, because the file does not set them:");
    for default in configuration.defaults() {
        let _ = write!(text, "\n  {} = {:?}", default.place, default.value);
    }
    if configuration.defaults().is_empty() {
        text.push_str(" none");
    }
    text.push_str("\nFixed in this build, and not in the file:");
    let in_force = in_force(configuration);
    for (name, value) in &in_force {
        let _ = write!(text, "\n  {name} = {value}");
    }
    let defaults: Vec<Value> = configuration
        .defaults()
        .iter()
        .map(|default| with_place(&default.place, "value", &default.value.into()))
        .collect();
    let same_names: Vec<Value> = configuration
        .same_names()
        .iter()
        .map(|same| with_place(&same.place, "first_line", &same.first.into()))
        .collect();
    let in_force = in_force
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value));
    Answer {
        text,
        document: Some(json!({
            "accepted": true,
            "level_table_confirmed": table.confirmation.is_some(),
            "level_table_rules_checked": false,
            "defaults": defaults,
            "same_names": same_names,
            "in_force": Value::Object(in_force.collect()),
        })),
        code: 0,
    }
}

fn with_place(place: &Place, name: &str, value: &Value) -> Value {
    json!({ "line": place.line, "key": place.key, name: value })
}

/// What a person may look for in the file and the node does not take from there, with the value it uses.
fn in_force(configuration: &Configuration) -> Vec<(&'static str, Value)> {
    let seconds = |duration: Duration| Value::from(duration.as_secs_f64());
    // Every limit by its name, so that a new one cannot be left out here.
    let Limits {
        poll_interval,
        misses_before_offline,
        request_timeout,
        longest_call,
        requests_per_second,
        longest_probe_wait,
        exchanges_kept,
        text_octets_kept,
        longest_text,
        inventory_objects,
        inventory_time,
        scan_wait,
    } = configuration.network().limits;
    vec![
        (
            "rule_period_seconds",
            configuration.rule().period().seconds().into(),
        ),
        ("poll_interval_seconds", seconds(poll_interval)),
        ("misses_before_offline", misses_before_offline.into()),
        ("request_timeout_seconds", seconds(request_timeout)),
        ("longest_call_seconds", seconds(longest_call)),
        ("requests_per_second", requests_per_second.into()),
        ("longest_probe_wait_seconds", seconds(longest_probe_wait)),
        ("exchanges_kept", exchanges_kept.into()),
        ("text_octets_kept", text_octets_kept.into()),
        ("longest_text_bytes", longest_text.into()),
        ("inventory_objects", inventory_objects.into()),
        ("inventory_time_seconds", seconds(inventory_time)),
        ("scan_wait_seconds", seconds(scan_wait)),
    ]
}
