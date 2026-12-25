//! What the journal says of a rule when its recorder stops in order.

use kelva_runtime::rule::ProgramKey;
use serde::Serialize;

use super::micros;
use crate::event::{Evaluated, Lost, Subject};

/// What a recorder knows of its rule at the end of its session, and no event has said.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SessionEnd {
    pub(crate) subject: Subject,
    pub(crate) session: u64,
    pub(crate) evaluated: Evaluated,
    /// The frames that the engine refused since the last event.
    pub(crate) refused: u64,
    /// What is missing since the last event.
    pub(crate) lost: Lost,
}

/// The recorder of a fault rule has stopped in order, after the last frame and after every event of the rule. The entry is
/// about the equipment. It is no event: the rule may have said nothing new since the last one.
///
/// After a crash there is none. A stop in order can leave none either, for example when the store was busy or failed, when an
/// event was not stored, and when the session had no event. Then the last event of the rule says what is known.
///
/// Times that end in `_utc_us` are of the civil clock, in microseconds since 1970. They are labels, because that clock can
/// be set.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(crate) struct RuleStopped {
    /// The id of the rule in the library, such as AHU-0039.
    rule: String,
    /// The SHA-256 of the source of the program that ran, in hexadecimal.
    program_key: String,
    /// The session of the recorder that ends here. It is the one in the events before this entry.
    #[cfg_attr(test, schemars(range(min = 1)))]
    session: u64,
    /// The last frame known to have had an answer, which is a fault or clear. Nothing when the rule never gave one. It can be
    /// from a session before this one.
    last_evaluated_utc_us: Option<i64>,
    /// The first frame after it that is known to have had none.
    not_evaluated_since_utc_us: Option<i64>,
    /// How many frames the engine refused since the last event.
    frames_refused: u64,
    /// How many frames came due since the last event and were recorded nowhere. Any of them may have had an answer.
    frames_lost: u64,
    /// How many events after the last one were given up, because the store failed for too long or because they were longer
    /// than an entry may be.
    events_lost: u64,
}

impl From<&SessionEnd> for RuleStopped {
    fn from(end: &SessionEnd) -> Self {
        let SessionEnd {
            subject,
            session,
            evaluated,
            refused,
            lost,
        } = end;
        let key: ProgramKey = subject.program.key;
        Self {
            rule: subject.rule.clone(),
            program_key: key.to_string(),
            session: *session,
            last_evaluated_utc_us: evaluated.last.map(micros),
            not_evaluated_since_utc_us: evaluated.not_since.map(micros),
            frames_refused: *refused,
            frames_lost: lost.frames,
            events_lost: lost.events,
        }
    }
}
