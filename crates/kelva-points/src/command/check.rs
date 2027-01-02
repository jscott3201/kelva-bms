//! Whether a request may become a claim, by what can be said without the device.

use std::time::{Duration, SystemTime};

use kelva_base::text::can_be_seen;

use super::claim::{Refusal, Refused};
use super::level::LevelTable;
use super::request::{AskedEnd, DEFAULT_LEASE, LONGEST_LEASE, WriteRequest};
use crate::point::{Accepts, Kind, Point, PointUnit, Scale};
use crate::sample::Value;

/// Checks `request` for a point that is `allowed`, or not allowed when there is none, and gives how long
/// the write lasts. `now` is the civil time. `on_loopback` is what [`loopback::check`] says of the point.
///
/// [`loopback::check`]: super::loopback::check
pub(super) fn check(
    request: &WriteRequest,
    table: &LevelTable,
    allowed: Option<&Point>,
    now: SystemTime,
    on_loopback: Result<(), Refused>,
) -> Result<Duration, Refused> {
    if table.confirmation().is_none() {
        let text = "nobody has confirmed the level table for this site";
        return Err(refused(Refusal::LevelTableNotConfirmed, text));
    }
    let Some(point) = allowed else {
        let text = "the point is not on the list of those that may be written";
        return Err(refused(Refusal::PointNotAllowed, text));
    };
    on_loopback?;
    if !request.level.is_offered() {
        let text = format!("nothing is written at the level {}", request.level.code());
        return Err(refused(Refusal::LevelNotOffered, text));
    }
    check_value(request, point)?;
    let length = length(request.end, now)?;
    if !can_be_seen(request.reason.as_str()) {
        return Err(refused(Refusal::NoReason, "a write needs a reason"));
    }
    if request.reason.is_cut() {
        let text = "a reason has at most 256 bytes";
        return Err(refused(Refusal::ReasonTooLong, text));
    }
    if request
        .reason
        .as_str()
        .contains(char::REPLACEMENT_CHARACTER)
    {
        let text = "the reason has a character that cannot be shown, such as a line break";
        return Err(refused(Refusal::ReasonNotPlain, text));
    }
    Ok(length)
}

pub(super) fn refused(rule: Refusal, text: impl Into<String>) -> Refused {
    Refused {
        rule,
        text: text.into(),
        try_again_in: None,
        altered_table: None,
    }
}

/// Whether the point takes the value. One that is out of range is refused and not moved into it.
fn check_value(request: &WriteRequest, point: &Point) -> Result<(), Refused> {
    let value = &request.value;
    if value.kind() != point.kind() || point.kind() == Kind::Text {
        let text = format!(
            "the point takes {} and not {}",
            kind_text(point.kind()),
            kind_text(value.kind())
        );
        return Err(refused(Refusal::WrongKind, text));
    }
    if matches!(value, Value::Number(number) if !number.is_finite()) {
        return Err(refused(
            Refusal::NotFinite,
            "the value is not a finite number",
        ));
    }
    if request.unit != point.unit() {
        let text = format!(
            "the point is in {}, and the value in {}",
            unit_text(point.unit()),
            unit_text(request.unit)
        );
        return Err(refused(Refusal::WrongUnit, text));
    }
    let outside = |value: &dyn std::fmt::Display,
                   first: &dyn std::fmt::Display,
                   last: &dyn std::fmt::Display| {
        let text = format!("{value} is not between {first} and {last}");
        Err(refused(Refusal::OutOfRange, text))
    };
    match (value, &point.accepts) {
        (
            Value::Number(value),
            Accepts::Number {
                range: Some(range), ..
            },
        ) if !range.contains(value) => outside(value, range.start(), range.end()),
        (Value::Multistate(value), Accepts::Multistate { range: Some(range) })
            if !range.contains(value) =>
        {
            outside(value, range.start(), range.end())
        }
        _ => Ok(()),
    }
}

fn length(end: AskedEnd, now: SystemTime) -> Result<Duration, Refused> {
    let length = match end {
        AskedEnd::Default => DEFAULT_LEASE,
        AskedEnd::After(length) => length,
        AskedEnd::At(end) => end.duration_since(now).unwrap_or_default(),
    };
    if length.is_zero() {
        return Err(refused(Refusal::EndNotAfterNow, "the end is not after now"));
    }
    if length > LONGEST_LEASE {
        let text = "a write lasts 7 days at most";
        return Err(refused(Refusal::EndTooFar, text));
    }
    Ok(length)
}

const fn kind_text(kind: Kind) -> &'static str {
    match kind {
        Kind::Number => "a number",
        Kind::Boolean => "on or off",
        Kind::Multistate => "the number of a state",
        Kind::Text => "a text",
    }
}

fn unit_text(unit: Option<PointUnit>) -> String {
    unit.map_or_else(
        || "no unit".to_owned(),
        |unit| match unit.scale {
            Scale::Absolute => unit.unit.code().to_owned(),
            Scale::Difference => format!("a difference in {}", unit.unit.code()),
        },
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::time::UNIX_EPOCH;

    use kelva_base::id::PointId;

    use super::*;
    use crate::command::level::Level;
    use crate::command::request::{PersonName, RequestKey, Writer};
    use crate::point::Unit;
    use crate::text::FieldText;

    const CELSIUS: PointUnit = PointUnit {
        unit: Unit::DegreesCelsius,
        scale: Scale::Absolute,
    };
    const NOW: SystemTime = UNIX_EPOCH;

    fn table() -> LevelTable {
        LevelTable::shipped().confirmed(PersonName::new("Ada").unwrap(), NOW)
    }

    fn setpoint() -> Point {
        Point {
            id: PointId::mint(NOW, [1; 10]).unwrap(),
            name: FieldText::new("supply air temperature setpoint"),
            accepts: Accepts::Number {
                unit: Some(CELSIUS),
                unit_is_stated: false,
                range: Some(10.0..=30.0),
            },
            stale_after: Duration::from_secs(90),
            enabled: true,
        }
    }

    fn request() -> WriteRequest {
        WriteRequest {
            key: RequestKey::new("one").unwrap(),
            writer: Writer::PersonAsNamed(PersonName::new("Ada").unwrap()),
            point: setpoint().id,
            level: Level::Operator,
            value: Value::Number(21.0),
            unit: Some(CELSIUS),
            reason: FieldText::new("it is cold"),
            end: AskedEnd::Default,
        }
    }

    /// The rule that refuses a request with `change`.
    fn rule(change: impl FnOnce(&mut WriteRequest)) -> Option<Refusal> {
        let mut request = request();
        change(&mut request);
        let checked = check(&request, &table(), Some(&setpoint()), NOW, Ok(()));
        checked.err().map(|refused| refused.rule)
    }

    #[test]
    fn each_rule_refuses_what_breaks_it_and_nothing_else() {
        let week = LONGEST_LEASE;
        let more = Duration::from_micros(1);
        assert_eq!(rule(|_| ()), None);
        for (rule_broken, change) in [
            (
                Refusal::LevelNotOffered,
                Box::new(|r: &mut WriteRequest| r.level = Level::Emergency)
                    as Box<dyn FnOnce(&mut WriteRequest)>,
            ),
            (
                Refusal::WrongKind,
                Box::new(|r| r.value = Value::Boolean(true)),
            ),
            (
                Refusal::WrongKind,
                Box::new(|r| r.value = Value::Text(FieldText::new("21"))),
            ),
            (
                Refusal::NotFinite,
                Box::new(|r| r.value = Value::Number(f64::NAN)),
            ),
            (
                Refusal::NotFinite,
                Box::new(|r| r.value = Value::Number(f64::INFINITY)),
            ),
            (Refusal::WrongUnit, Box::new(|r| r.unit = None)),
            (
                Refusal::WrongUnit,
                Box::new(|r| {
                    r.unit = Some(PointUnit {
                        scale: Scale::Difference,
                        ..CELSIUS
                    })
                }),
            ),
            (
                Refusal::WrongUnit,
                Box::new(|r| {
                    r.unit = Some(PointUnit {
                        unit: Unit::DegreesFahrenheit,
                        ..CELSIUS
                    })
                }),
            ),
            (
                Refusal::OutOfRange,
                Box::new(|r| r.value = Value::Number(30.1)),
            ),
            (
                Refusal::OutOfRange,
                Box::new(|r| r.value = Value::Number(9.9)),
            ),
            (
                Refusal::EndNotAfterNow,
                Box::new(|r| r.end = AskedEnd::After(Duration::ZERO)),
            ),
            (
                Refusal::EndNotAfterNow,
                Box::new(|r| r.end = AskedEnd::At(NOW)),
            ),
            (
                Refusal::EndNotAfterNow,
                Box::new(move |r| r.end = AskedEnd::At(NOW - more)),
            ),
            (
                Refusal::EndTooFar,
                Box::new(move |r| r.end = AskedEnd::After(week + more)),
            ),
            (
                Refusal::EndTooFar,
                Box::new(move |r| r.end = AskedEnd::At(NOW + week + more)),
            ),
            (
                Refusal::EndTooFar,
                Box::new(|r| r.end = AskedEnd::After(Duration::MAX)),
            ),
            (
                Refusal::NoReason,
                Box::new(|r| r.reason = FieldText::new(" ")),
            ),
            (
                Refusal::ReasonTooLong,
                Box::new(|r| r.reason = FieldText::new(&"r".repeat(257))),
            ),
        ] {
            assert_eq!(rule(change), Some(rule_broken));
        }
        for end in [
            AskedEnd::After(week),
            AskedEnd::At(NOW + week),
            AskedEnd::After(more),
        ] {
            assert_eq!(rule(|r| r.end = end), None, "{end:?}");
        }
        for edge in [10.0, 30.0] {
            assert_eq!(rule(|r| r.value = Value::Number(edge)), None, "{edge}");
        }
    }

    #[test]
    fn the_first_rule_that_is_broken_is_the_one_that_refuses() {
        let mut worst = request();
        worst.level = Level::Agent;
        worst.value = Value::Number(f64::NAN);
        worst.reason = FieldText::new("");
        let off = || Err(refused(Refusal::NotOnLoopback, ""));
        let rule = |table: &LevelTable, point: Option<&Point>, on_loopback| {
            let checked = check(&worst, table, point, NOW, on_loopback);
            checked.unwrap_err().rule
        };
        let unconfirmed = LevelTable::shipped();
        let (none, setpoint) = (None, Some(&setpoint()));
        assert_eq!(
            rule(&unconfirmed, none, off()),
            Refusal::LevelTableNotConfirmed
        );
        assert_eq!(rule(&table(), none, off()), Refusal::PointNotAllowed);
        assert_eq!(rule(&table(), setpoint, off()), Refusal::NotOnLoopback);
        assert_eq!(rule(&table(), setpoint, Ok(())), Refusal::LevelNotOffered);
    }

    #[test]
    fn no_level_but_the_operators_is_written() {
        for level in Level::ALL {
            let refused = (level != Level::Operator).then_some(Refusal::LevelNotOffered);
            assert_eq!(rule(|request| request.level = level), refused, "{level:?}");
        }
    }

    #[test]
    fn a_refusal_says_the_range_and_the_unit() {
        let text = |change: &dyn Fn(&mut WriteRequest)| {
            let mut request = request();
            change(&mut request);
            let checked = check(&request, &table(), Some(&setpoint()), NOW, Ok(()));
            checked.unwrap_err().text
        };
        assert_eq!(
            text(&|request| request.value = Value::Number(31.5)),
            "31.5 is not between 10 and 30"
        );
        assert_eq!(
            text(&|request| request.unit = None),
            "the point is in DEG_C, and the value in no unit"
        );
    }
}
