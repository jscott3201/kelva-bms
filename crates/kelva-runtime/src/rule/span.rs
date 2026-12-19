//! How long a program in a fresh state needs before it can have found a fault.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use oce_api::{CatalogDefault, CatalogEntry, Topology, TopologyBlock, catalog};

use super::{FAULT, RuleError};
use crate::period::Period;

/// The longest sum of delays along any one path to `yFault`.
///
/// Delays that follow one another add up, and delays side by side do not. A delay ends in a frame and
/// not between two, so each one counts as whole periods: at 5 s, two of 7 s in a row take 20 s. The
/// lengths are the program's own, as the engine holds them.
///
/// A block on such a path that remembers something for which no time is known is refused, and so is a
/// source that changes with time by itself. A path ends at an input of the program and nowhere else: a
/// port that nothing is known to feed is refused too. `prefix` is what every name in the program begins
/// with.
pub(super) fn of(topology: &Topology, prefix: &str, period: Period) -> Result<Duration, RuleError> {
    let mut block_of = HashMap::new();
    for block in &topology.blocks {
        for output in &block.outputs {
            block_of.insert(&**output, block);
        }
    }
    let source_of: HashMap<&str, &str> = topology
        .connections
        .iter()
        .map(|connection| (&*connection.to, &*connection.from))
        .collect();
    let from_outside: HashSet<&str> = topology.external_inputs.iter().map(|it| &**it).collect();
    let refuse =
        |name: &str| RuleError::NoKnownSpan(name.strip_prefix(prefix).unwrap_or(name).to_owned());
    // The blocks that feed a block. An input of the program is fed by none.
    let before = |block: &TopologyBlock| -> Result<Vec<&TopologyBlock>, RuleError> {
        let mut feeding = Vec::new();
        for input in &block.inputs {
            match source_of.get(&**input) {
                Some(source) => feeding.push(*block_of.get(source).ok_or_else(|| refuse(source))?),
                None if from_outside.contains(&**input) => {}
                None => return Err(refuse(input)),
            }
        }
        Ok(feeding)
    };

    let fault = topology
        .boundary_outputs
        .iter()
        .find(|output| output.path.strip_prefix(prefix) == Some(FAULT))
        .ok_or(RuleError::NoFaultOutput)?;
    let Some(&last) = block_of.get(&*fault.driver_path) else {
        // An input of the program that is its fault output as well waits for nothing.
        let mut straight_through = topology.pass_through.iter();
        return if straight_through.any(|pair| pair.output == fault.path) {
            Ok(Duration::ZERO)
        } else {
            Err(refuse(&fault.driver_path))
        };
    };

    // The periods up to and with each block. `None` while those before it are being worked out: a
    // block that meets itself there is in a loop. It keeps its own stack, so that a long program cannot
    // use up the thread's.
    let mut periods: HashMap<&str, Option<u64>> = HashMap::new();
    let mut open = vec![last];
    while let Some(&block) = open.last() {
        let name = &*block.instance_path;
        if let Some(Some(_)) = periods.get(name) {
            open.pop();
            continue;
        }
        let own = own_periods(block, period).ok_or_else(|| refuse(name))?;
        periods.insert(name, None);
        let mut longest = 0;
        let mut all_known = true;
        for earlier in before(block)? {
            match periods.get(&*earlier.instance_path) {
                Some(Some(known)) => longest = longest.max(*known),
                Some(None) => return Err(refuse(&earlier.instance_path)),
                None => {
                    open.push(earlier);
                    all_known = false;
                }
            }
        }
        if all_known {
            periods.insert(name, Some(longest.saturating_add(own)));
        }
    }
    let total = periods.get(&*last.instance_path).copied().flatten();
    let total = total.unwrap_or_default();
    Ok(Duration::from_secs(total.saturating_mul(period.seconds())))
}

/// The periods for which a block by itself can hold back what it sees. `None` when nobody can say.
///
/// Classes with a time of their own are added with the rules that need them (AIO-198): a `UnitDelay`
/// will count its period, and a `Sampler` nothing, because it samples at once.
fn own_periods(block: &TopologyBlock, period: Period) -> Option<u64> {
    let class = &*block.class_iri;
    let entry = catalog().iter().find(|entry| entry.class_path == class)?;
    match class {
        "CDL.Logical.TrueDelay" => {
            let periods = (parameter(block, entry, "delayTime")? / period.seconds() as f64).ceil();
            // Below zero is no delay. Past the end of the type the cast gives the largest number.
            periods.is_finite().then_some(periods as u64)
        }
        // They remember their last output only when they have a hysteresis.
        "CDL.Reals.Greater"
        | "CDL.Reals.GreaterThreshold"
        | "CDL.Reals.Less"
        | "CDL.Reals.LessThreshold" => (parameter(block, entry, "h")? == 0.0).then_some(0),
        _ => {
            let moves_by_itself = class.contains(".Sources.") && !class.ends_with(".Constant");
            (!entry.stateful && !moves_by_itself).then_some(0)
        }
    }
}

/// The number that a block runs with: the program's, or its class's default where the program gives
/// none.
fn parameter(block: &TopologyBlock, entry: &CatalogEntry, name: &str) -> Option<f64> {
    if let Some((_, value)) = block.params.iter().find(|(own, _)| &**own == name) {
        return value.as_real().ok();
    }
    let mut defaults = entry.param_defaults.iter();
    match defaults.find(|own| own.name == name)?.default {
        CatalogDefault::Real(default) => Some(default),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
