//! A file that the node takes, and how a test changes it.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::id::{DeviceId, EquipmentId, Id, Kind, NetworkId};
use kelva_node::configuration::{At, Configuration, Finding, Place, Problem, Refused, check};

use crate::made_up_zones::none;
use crate::node_user::{self, Identity};

/// The rule that this build runs, and its inputs.
pub const RULE: &str = "AHU-0039";
pub const COMMAND: &str = "Start_Stop_Command__Supply_Fan";
pub const STATUS: &str = "Fan_On_Off_Status__Supply_Fan";

/// The id number `number` of its kind.
pub fn id<K: Kind>(number: u16) -> Id<K> {
    let [_, random] = number.to_be_bytes();
    Id::mint(
        UNIX_EPOCH + Duration::from_secs(number.into()),
        [random; 10],
    )
    .unwrap()
}

pub fn program_key() -> String {
    let bundle = open_control_library::bundle(RULE).unwrap();
    let rule = kelva_runtime::rule::FaultRule::load(bundle).unwrap();
    rule.identity().key.to_string()
}

/// A file with a point of every kind. Every table has a comment with its name, so that a test finds its
/// line. Point 1 is the command and point 2 the status of the fan.
pub fn good() -> String {
    let network: NetworkId = id(1);
    let device: DeviceId = id(1);
    let equipment: EquipmentId = id(1);
    let [command, status, temperature, damper, mode, note] =
        [1, 2, 3, 4, 5, 6].map(id::<kelva_base::id::kind::Point>);
    let key = program_key();
    format!(
        r#"# A supply fan.
[site]
time_zone = "America/Chicago"

[network]
id = "{network}"
interface = "192.0.2.10"
port = 47808
broadcast = "192.0.2.255"

[device]
id = "{device}"
instance = 1001
address = "192.0.2.20:47808"

[[points]] # command
id = "{command}"
name = "Supply fan command"
device = "{device}"
object_type = "binary-output"
object_instance = 1
property = "present-value"
kind = "boolean"
stale_after_seconds = 14

[[points]] # status
id = "{status}"
name = "Supply fan status"
device = "{device}"
object_type = "binary-input"
object_instance = 2
property = "present-value"
kind = "boolean"
stale_after_seconds = 13

[[points]] # temperature
id = "{temperature}"
name = "Supply air temperature"
device = "{device}"
object_type = "analog-input"
object_instance = 3
property = "present-value"
kind = "number"
unit = "DEG_C"
scale = "absolute"
range = [-40, 85.5]
stale_after_seconds = 60

[[points]] # damper
id = "{damper}"
name = "Outdoor air damper"
device = "{device}"
object_type = "analog-output"
object_instance = 4
property = "present-value"
kind = "number"
unit = "none"
range = [0.0, 100.0]
stale_after_seconds = 900

[[points]] # mode
id = "{mode}"
name = "Operating mode"
device = "{device}"
object_type = "multi-state-value"
object_instance = 5
property = "present-value"
kind = "multistate"
range = [1, 4]
stale_after_seconds = 61

[[points]] # note
id = "{note}"
name = "Nöte of the site"
device = "{device}"
object_type = "characterstring-value"
object_instance = 6
property = "present-value"
kind = "text"
stale_after_seconds = 62

[rule]
library_id = "{RULE}"
program_key = "{key}"
equipment = "{equipment}"

[[rule.inputs]] # of command
input = "{COMMAND}"
point = "{command}"
device_fault = "pass"
device_fault_reason = "The board reports a fault that it does not have"
out_of_service = "hold"

[[rule.inputs]] # of status
input = "{STATUS}"
point = "{status}"

[level_table]
confirmed = true
confirmed_by = "A. Person"
confirmed_at = 2026-12-19T14:30:00Z

[level_table.priorities]
emergency = 7
operator = 8
demand = 10
agent = 12
request = 13
sequence = 14
schedule = 15

[allow_list]
points = [
  "{command}",
  "{damper}",
]

[store]
path = "/var/lib/kelva/node.db"

[api]
address = "127.0.0.1:8080"
commands_per_minute = 45
"#
    )
}

/// `text` with the one `old` in it changed to `new`.
pub fn edit(text: &str, old: &str, new: &str) -> String {
    assert_eq!(text.matches(old).count(), 1, "{old:?} is in the file once");
    text.replacen(old, new, 1)
}

/// The good file with the one line that begins with `key` after the line that has `after` changed to
/// `new`. An empty `new` takes the line out.
pub fn set(after: &str, key: &str, new: &str) -> String {
    set_in(&good(), after, key, new)
}

pub fn set_in(text: &str, after: &str, key: &str, new: &str) -> String {
    let begin = text.find(after).unwrap();
    let begin = begin + text[begin..].find(&format!("\n{key} = ")).unwrap() + 1;
    let end = begin + text[begin..].find('\n').unwrap() + 1;
    let new = if new.is_empty() {
        String::new()
    } else {
        format!("{new}\n")
    };
    format!("{}{new}{}", &text[..begin], &text[end..])
}

/// The line, from 1, of the first `needle` in the text.
pub fn line_of(text: &str, needle: &str) -> usize {
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is in the file"));
    1 + text[..at].matches('\n').count()
}

pub fn accepted(text: &str) -> Configuration {
    check(text.as_bytes(), &none()).unwrap_or_else(|refused| panic!("{refused}"))
}

pub fn refused(text: &str) -> Refused {
    match check(text.as_bytes(), &none()) {
        Ok(_) => panic!("the file is accepted"),
        Err(refused) => refused,
    }
}

/// The name of the problem, as the type has it.
pub fn name_of(problem: &Problem) -> String {
    let words = format!("{problem:?}");
    let name = words.split(|end: char| !end.is_alphanumeric());
    name.into_iter().next().unwrap().to_owned()
}

/// The place of a finding, which is one in the file.
pub fn place_of(finding: &Finding) -> &Place {
    let At::File(place) = &finding.place else {
        panic!("{finding}");
    };
    place
}

/// Every finding as its line, its key and the name of the problem.
pub fn found(text: &str) -> Vec<(usize, String, String)> {
    let refused = refused(text);
    assert_eq!(refused.more, 0);
    let findings = refused.findings.iter().map(|it| {
        let place = place_of(it);
        (place.line, place.key.clone(), name_of(&it.problem))
    });
    findings.collect()
}

/// Asserts that this is all that is wrong with the file. Each is the first text in its line, the key and
/// the name of the problem.
#[track_caller]
pub fn assert_found(text: &str, expected: &[(&str, &str, &str)]) {
    let lines = expected
        .iter()
        .map(|&(at, key, name)| (line_of(text, at), key, name));
    assert_found_at(text, &lines.collect::<Vec<_>>());
}

/// The same, with the number of each line.
#[track_caller]
pub fn assert_found_at(text: &str, expected: &[(usize, &str, &str)]) {
    let found = found(text);
    let found: Vec<_> = found
        .iter()
        .map(|(line, key, name)| (*line, key.as_str(), name.as_str()))
        .collect();
    assert_eq!(found, expected);
}

/// An empty folder that is gone when the test ends, and which folder it is.
pub struct Folder(pub PathBuf, pub Identity);

impl Folder {
    pub fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-node-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&path);
        let made = node_user::make_folder(&path);
        Self(path, made)
    }

    pub fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
