//! The front matter of a rule's card.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;

use super::{RuleError, Severity, Timer};

/// What the host reads from a card. The rest of it is for people.
#[derive(Debug)]
pub(super) struct Card {
    pub(super) severity: Severity,
    parameters: BTreeMap<String, Parameter>,
}

#[derive(Deserialize)]
struct FrontMatter {
    severity: u8,
    #[serde(default)]
    params: BTreeMap<String, Parameter>,
}

#[derive(Debug, Deserialize)]
struct Parameter {
    /// A number for a timer. Another parameter may have any kind of value.
    default: serde_json::Value,
    unit: Option<String>,
    /// The parameter of the program that holds the value, such as `startHeld.delayTime`.
    cxf: Option<String>,
}

impl Card {
    pub(super) fn read(card: &str) -> Result<Self, RuleError> {
        let front_matter = card
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
            .map(|(front_matter, _)| front_matter)
            .ok_or_else(|| RuleError::Card("it has no front matter".to_owned()))?;
        let FrontMatter { severity, params } = serde_saphyr::from_str(front_matter)
            .map_err(|error| RuleError::Card(error.without_snippet().to_string()))?;
        let severity = match severity {
            1 => Severity::Critical,
            2 => Severity::High,
            3 => Severity::Warning,
            4 => Severity::Info,
            other => return Err(RuleError::Card(format!("it has the severity {other}"))),
        };
        Ok(Self {
            severity,
            parameters: params,
        })
    }

    /// The card's parameters that are times, each of them as long as `in_program` says that the
    /// program has it.
    pub(super) fn timers(
        &self,
        in_program: impl Fn(&str) -> Option<f64>,
    ) -> Result<Vec<Timer>, RuleError> {
        self.parameters
            .iter()
            .filter(|(_, parameter)| parameter.unit.as_deref() == Some("s"))
            .map(|(name, parameter)| {
                let seconds = parameter.default.as_f64();
                let runs = parameter.cxf.as_deref().and_then(&in_program);
                let length = seconds
                    .filter(|_| seconds == runs)
                    .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
                    .ok_or_else(|| RuleError::CardDisagrees(name.clone()))?;
                Ok(Timer {
                    name: name.clone(),
                    length,
                })
            })
            .collect()
    }
}
