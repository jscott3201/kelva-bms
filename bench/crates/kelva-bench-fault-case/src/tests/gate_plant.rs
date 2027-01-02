//! The faults of a case on the gate plant, by cases that are run step by step beside the same run without a fault.

use std::fmt::Write;

use kelva_bench_plant::{Moment, Points, STEP_MS, StepInput, VERSION, Value};

use super::{place, rows, taken, with};
use crate::Kind;
use crate::gate_plant::{Prepared, Refusal, prepare};

mod clock;
mod drifts;
mod kinds;
mod lists;
mod refusals;
mod runs;
mod silence;
mod steps;

/// A case on a winter day, whose plant starts at midnight and which begins `warmup_s` later and lasts `duration_s`. Every item
/// of the plant is in it. Each line of `faults` is one, which [`fault`] writes out, and they get the ids `f1`, `f2` and so on.
///
/// `source` is on line 5, `clock` on line 6, the air handler on line 8, and the first fault on line 16.
fn file(warmup_s: i64, duration_s: i64, faults: &str) -> String {
    let [hour, minute, second] = [warmup_s / 3_600 % 24, warmup_s / 60 % 60, warmup_s % 60];
    let faults = faults.lines().map(str::trim).filter(|row| !row.is_empty());
    let mut written = Vec::new();
    for (number, row) in (1..).zip(faults) {
        written.push(fault(number, row));
    }
    let mut boxes = String::new();
    for number in 1..=5 {
        let class = "brick:Variable_Air_Volume_Box";
        write!(
            boxes,
            ",\n    {{\"id\": \"vav{number}\", \"class\": \"{class}\"}}"
        )
        .unwrap();
    }
    format!(
        r#"{{
  "schema": "ocl/fault-case/v1",
  "id": "on-the-gate-plant",
  "title": "A case for the gate plant",
  "source": {{"kind": "simulated", "plant": "kelva/gate-plant", "plant_version": "{VERSION}", "weather": "winter", "warmup_s": {warmup_s}, "seed": 7}},
  "clock": {{"start": "2027-01-12T{hour:02}:{minute:02}:{second:02}", "timezone": "America/Chicago", "duration_s": {duration_s}, "step_s": 10}},
  "equipment": [
    {{"id": "ahu1", "class": "brick:Air_Handling_Unit"}}{boxes}
  ],
  "faults": [
{}
  ]
}}
"#,
        written.join(",\n")
    )
}

/// A fault from a row such as `ahu1 bias Mixed_Air_Temperature_Sensor 2 K | 600 1200`. Behind the part stands the size with its
/// unit, or the form of a dropout. The time ends with `null` for the end of the case. A sensor is seen by both, and a whole
/// device by the recorder. Noise has the seed 5.
fn fault(number: usize, row: &str) -> String {
    let [[what, time]] = rows(row).collect::<Vec<_>>()[..] else {
        panic!("one row: {row}");
    };
    let words: Vec<_> = what.split(' ').collect();
    let (from_s, to_s) = time.split_once(' ').unwrap();
    let [item, kind, part] = words[..3] else {
        panic!("an item, a kind and a part: {row}");
    };
    let (_, its_kind) = Kind::ALL.iter().find(|(word, _)| *word == kind).unwrap();
    let acts_on = format!("{:?}", its_kind.acts_on()).to_lowercase();
    let mut rest = String::new();
    match words[3..] {
        [] => {}
        [form] => write!(rest, r#", "form": "{form}""#).unwrap(),
        [value, unit] => {
            write!(rest, r#", "size": {{"value": {value}, "unit": "{unit}"}}"#).unwrap();
        }
        _ => panic!("a size or a form: {row}"),
    }
    if acts_on == "sensor" {
        rest += match part {
            "all_points" => r#", "seen_by": ["recorder"]"#,
            _ => r#", "seen_by": ["controller", "recorder"]"#,
        };
    }
    if kind == "noise" {
        rest += r#", "seed": 5"#;
    }
    format!(
        r#"    {{"id": "f{number}", "equipment": "{item}", "part": "{part}", "acts_on": "{acts_on}", "kind": "{kind}", "from_s": {from_s}, "to_s": {to_s}{rest}}}"#
    )
}

/// What the gate plant says to a case that the reader takes.
fn refusal(text: &str) -> Refusal {
    match prepare(&taken(text)) {
        Ok(_) => panic!("this was taken: {text}"),
        Err(refusal) => refusal,
    }
}

/// A prepared case that is run.
#[derive(Clone)]
struct Run {
    it: Prepared,
    warmup_s: i64,
}

impl Run {
    fn of(text: &str) -> Self {
        let case = taken(text);
        let crate::Source::Simulated(source) = &case.source else {
            panic!("a simulated case: {text}");
        };
        Self {
            it: prepare(&case).unwrap_or_else(|refusal| panic!("{refusal}: {text}")),
            warmup_s: source.warmup_s,
        }
    }

    /// The second of the case at which the plant stands.
    fn second(&self) -> i64 {
        self.it.plant.moment().step as i64 * 10 - self.warmup_s
    }

    /// One step.
    fn step(&mut self) {
        let Prepared {
            plant,
            loops,
            faults,
        } = &mut self.it;
        let until_ms = (plant.moment().step + 1) * STEP_MS;
        let input = |moment: Moment<'_>| StepInput {
            overrides: faults.overrides(moment.step),
            ..loops.input(moment)
        };
        plant.advance_to(until_ms, input).unwrap();
    }

    /// Goes on until the plant stands at `second`.
    fn until(&mut self, second: i64) {
        while self.second() < second {
            self.step();
        }
        assert_eq!(self.second(), second);
    }

    fn row(&self) -> Points {
        self.it.loops.points(self.it.plant.moment())
    }

    /// The point `name` of the air handler or of a box. `None` is a reading that is missing.
    fn point(&self, of: Option<usize>, name: &str) -> Option<Value> {
        let row = self.row();
        let mut found = row.iter().filter(|it| it.0 == of && it.1.name == name);
        found.next().unwrap().2
    }

    /// The same of a point that is a number.
    fn real(&self, of: Option<usize>, name: &str) -> f64 {
        match self.point(of, name) {
            Some(Value::Real(value)) => value,
            other => panic!("{name}: {other:?}"),
        }
    }

    /// Everything that the plant has and serves, to the bit: the text of a number is another one for each.
    fn bytes(&self) -> String {
        format!("{:?} {:?}", self.it.plant.state(), self.row())
    }
}

/// The bytes after each step of the whole case.
fn bytes_of_a_run(text: &str) -> Vec<String> {
    let mut run = Run::of(text);
    let last = taken(text).clock.duration_s;
    let mut all = vec![run.bytes()];
    while run.second() < last {
        run.step();
        all.push(run.bytes());
    }
    all
}
