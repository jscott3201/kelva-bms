//! How long an event of a rule can be, so that none is refused in the middle of a fault.
//!
//! Everything in an event has an end: a text from outside is cut, a number has so many digits, and the names are those of
//! the program. So the longest one is known before the rule runs.

use std::error::Error;
use std::fmt;

use kelva_base::journal::LONGEST_BODY;
use kelva_points::point::Kind;
use kelva_points::sample::Value;
use kelva_points::text::FieldText;
use kelva_runtime::rule::{FaultRule, ProgramIdentity};

use super::code::{Code, Word};
use super::{FlagsSeen, InputSeen, OutputGiven, RuleAnswered, bounded};

/// A rule can have an event that is longer than an entry may be, so nobody can promise that all it says is recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventTooLong {
    /// The id of the rule.
    pub rule: String,
    /// How many bytes the body of its longest event can have. The body of an entry may have [`LONGEST_BODY`].
    pub longest: usize,
}

impl fmt::Display for EventTooLong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { rule, longest } = self;
        write!(
            f,
            "an event of the rule {rule} can have {longest} bytes, and an entry of the node journal takes {LONGEST_BODY} \
             at most"
        )
    }
}

impl Error for EventTooLong {}

/// Whether every event that `rule` can have fits into an entry of the node journal, whatever its points and the engine say.
/// Ask it before the rule runs. The answer is how many bytes the body of the longest one can have. The rest of an entry has
/// a room of its own.
///
/// # Errors
///
/// [`EventTooLong`] when they are more than [`LONGEST_BODY`].
pub fn longest_event_fits(rule: &FaultRule) -> Result<usize, EventTooLong> {
    fits(&longest_event(
        rule.id(),
        rule.identity(),
        rule.inputs(),
        rule.outputs(),
    ))
}

/// The same for a rule that has this for its longest event.
fn fits(longest_event: &RuleAnswered) -> Result<usize, EventTooLong> {
    let longest = length(longest_event);
    if longest <= LONGEST_BODY {
        return Ok(longest);
    }
    let rule = longest_event.rule.clone();
    Err(EventTooLong { rule, longest })
}

/// The bytes of the body, written as that of an entry is. So what JSON makes of a text is counted in.
pub(crate) fn length(body: &RuleAnswered) -> usize {
    // Nothing in it can fail to become JSON.
    serde_json::to_string(body).map_or(usize::MAX, |json| json.len())
}

/// The body that says everything at once, each thing at its longest. No event of this rule has a longer one.
///
/// It is more than the longest that there is. No answer has a held input and a message of the engine, which is some hundred
/// bytes. And each input is counted with a text for its value, also one that takes a number: that is 486 bytes more for each
/// of these. So a rule is refused from about 23 number inputs on, and up to about 82 would fit if every value were a number.
pub(crate) fn longest_event<'a>(
    rule: &str,
    program: &ProgramIdentity,
    inputs: impl Iterator<Item = &'a str>,
    outputs: impl Iterator<Item = (&'a str, Kind)>,
) -> RuleAnswered {
    let inputs = inputs.map(|name| InputSeen {
        name: bounded(name),
        // Also for an input that takes numbers. The node has one table of points, binds the rule on it and runs it on it,
        // and refuses there to bind a point of another kind. But a frame records what the table of that moment has, and
        // nothing in the runtime says that it is the one of the binding. Once points can change while the node runs, that is
        // a way in the node too. The frame is held then, and what came is what helps to find out why.
        value: Some(longest_value(Kind::Text)),
        quality: Some(Word(Code::longest())),
        flags: Some(FlagsSeen {
            in_alarm: false,
            fault: false,
            overridden: false,
            out_of_service: false,
        }),
    });
    let inputs: Vec<_> = inputs.collect();
    let names = inputs.iter().map(|input| input.name.clone());
    let in_json = |name: &String| serde_json::to_string(name).map_or(usize::MAX, |json| json.len());
    RuleAnswered {
        rule: bounded(rule),
        program_key: program.key.to_string(),
        content_id: program.content_id.clone(),
        engine_version: program.engine_version.clone(),
        session: u64::MAX,
        answer: Word(Code::longest()),
        reason: Some(Word(Code::longest())),
        not_running: Some(Word(Code::longest())),
        held_input: names.max_by_key(in_json),
        held_cause: Some(Word(Code::longest())),
        engine_message: Some(longest_text()),
        run_number: u64::MAX,
        run_cause: Word(Code::longest()),
        stored_state: Some(Word(Code::longest())),
        stored_state_gap_ns: Some(u64::MAX),
        run_offset_ms: u64::MAX,
        run_origin_ns: u64::MAX,
        frame_number: u64::MAX,
        engine_time_ns: u64::MAX,
        due_ns: u64::MAX,
        read_utc_us: i64::MIN,
        continuous: false,
        out_of_service_input: false,
        inputs,
        outputs: outputs
            .map(|(name, kind)| OutputGiven {
                name: bounded(name),
                value: longest_value(kind),
            })
            .collect(),
        last_evaluated_utc_us: Some(i64::MIN),
        not_evaluated_since_utc_us: Some(i64::MIN),
        frames_refused: u64::MAX,
        frames_lost: u64::MAX,
        events_lost: u64::MAX,
    }
}

/// A text from outside of which JSON makes the most, which is two bytes of each. What would become six is
/// [replaced](FieldText::new) in every text.
fn longest_text() -> String {
    "\"".repeat(FieldText::MAX_LEN)
}

fn longest_value(kind: Kind) -> String {
    match kind {
        // As many digits as a number can need, a sign and the lowest exponent.
        Kind::Number => Value::Number(-f64::MIN_POSITIVE),
        Kind::Boolean => Value::Boolean(false),
        Kind::Multistate => Value::Multistate(u64::MAX),
        Kind::Text => Value::Text(FieldText::new(&longest_text())),
    }
    .to_stored()
}

#[cfg(test)]
pub(crate) mod tests;
