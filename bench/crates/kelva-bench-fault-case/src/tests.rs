//! What a case can say and what it cannot, by files that the tests write themselves. The library's own examples come with
//! its pin (AIO-1292).

use std::fmt::Debug;

use crate::{Case, CaseError};

mod bounds;
mod faults;
mod gate_plant;
mod refused;
mod strict;
mod taken;
mod units;

/// A simulated case with every part that one can have. The rows of the tests change one thing in it, and name its lines.
const PLAIN: &str = r#"{
  "schema": "ocl/fault-case/v1",
  "id": "cold-office",
  "title": "The outdoor air damper stays shut",
  "source": {
    "kind": "simulated",
    "plant": "kelva/gate-plant",
    "plant_version": "0123456789abcdef",
    "weather": "winter",
    "warmup_s": 86400,
    "seed": 7
  },
  "clock": {
    "start": "2027-01-12T00:00:00",
    "timezone": "America/Chicago",
    "duration_s": 86400,
    "step_s": 60
  },
  "equipment": [
    {
      "id": "ahu1",
      "class": "brick:Air_Handling_Unit",
      "serves": ["floor-2"],
      "facts": {
        "share": {"value": 0.3, "unit": "1"},
        "has_coil": {"value": true, "unit": "bool"},
        "least": {
          "by": "Speed_Sensor__Supply_Fan",
          "by_unit": "%",
          "table": [[10, 15], [50, 10.5]],
          "unit": "L/s"
        },
        "most": {"point": "Supply_Air_Flow_Sensor"}
      }
    },
    {"id": "vav1", "class": "brick:Variable_Air_Volume_Box"}
  ],
  "faults": [
    {
      "id": "f1",
      "equipment": "ahu1",
      "part": "Outside_Damper",
      "acts_on": "actuator",
      "kind": "stuck",
      "size": {"value": 20, "unit": "%"},
      "from_s": 600,
      "to_s": 1200
    }
  ],
  "readings": {
    "seed": 9,
    "changes": [
      {"point": "Mixed_Air_Temperature_Sensor", "unit": "K", "offset": 0.3, "noise_sd": 0.1}
    ]
  },
  "context": [
    {"id": "c1", "kind": "note", "says": "A team stays late.", "by": "tenant_contact", "known_from_s": 90},
    {
      "id": "c2",
      "kind": "hold",
      "area": "floor-2",
      "from_s": -7200,
      "to_s": null,
      "by": "operator",
      "known_from_s": null,
      "replaces": "c1"
    }
  ],
  "offered_fix": {
    "equipment": "ahu1",
    "point": "Start_Stop_Command__Supply_Fan",
    "to": {"value": false, "unit": "bool"},
    "offered_from_s": 12000,
    "until_s": 100000,
    "ends_s": 200000
  }
}
"#;

/// A recorded case.
const RECORDED: &str = r#"{
  "schema": "ocl/fault-case/v1",
  "id": "measured-unit",
  "title": "A measured unit",
  "source": {
    "kind": "recorded",
    "dataset": "https://doi.org/10.1234/5678",
    "version": "2",
    "file_digest": "sha256:00000000000000000000000000000000000000000000000000000000000000ff",
    "licence": "CC BY 4.0",
    "measured": true
  },
  "clock": {"start": "2000-01-01T00:00:00", "timezone": "UTC", "duration_s": 86400, "step_s": 60},
  "equipment": [{"id": "ahu1", "class": "brick:Air_Handling_Unit"}],
  "faults": [
  ]
}
"#;

/// `text` with the first `old` in it replaced.
fn with(text: &str, old: &str, new: &str) -> String {
    assert!(text.contains(old), "{old} is not in the file");
    text.replacen(old, new, 1)
}

/// The columns of each row of `table`.
fn rows<const N: usize>(table: &str) -> impl Iterator<Item = [&str; N]> {
    let rows = table.lines().filter(|row| !row.trim().is_empty());
    rows.map(|row| {
        let columns: Vec<_> = row.split('|').map(str::trim).collect();
        columns
            .try_into()
            .unwrap_or_else(|_| panic!("a row has {N} columns: {row}"))
    })
}

fn refused(text: &str) -> CaseError {
    match Case::parse(text.as_bytes()) {
        Ok(_) => panic!("this was taken: {text}"),
        Err(error) => error,
    }
}

/// The name and the place of the error for `text`, as the tables write them.
fn place(text: &str) -> String {
    let error = refused(text);
    format!("{} {} {}", error.line, error.name, error.pointer)
}

fn taken(text: &str) -> Case {
    Case::parse(text.as_bytes()).unwrap_or_else(|error| panic!("{error}: {text}"))
}

/// Each of `parts` stands in what `read` holds, one behind the other.
fn holds<'a>(read: &impl Debug, parts: impl Iterator<Item = &'a str>) {
    let text = format!("{read:?}");
    let mut rest = text.as_str();
    for part in parts.map(str::trim) {
        let (_, behind) = rest
            .split_once(part)
            .unwrap_or_else(|| panic!("no {part} in {rest}"));
        rest = behind;
    }
}

/// `text` with each `<x*3>` written out as `xxx`.
fn written_out(text: &str) -> String {
    let Some((before, rest)) = text.split_once('<') else {
        return text.to_owned();
    };
    let (repeated, behind) = rest.split_once('>').unwrap();
    let (what, times) = repeated.split_once('*').unwrap();
    format!("{before}{}{behind}", what.repeat(times.parse().unwrap()))
}
