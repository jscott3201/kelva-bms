//! The third pass: the parts of the file fit together, and the crates that will take them do.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::Clock;
use kelva_base::id::PointId;
use kelva_drivers::bacnet::Limits;
use kelva_points::point::{Accepts, Kind, Point};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;
use kelva_runtime::binding::{BindingCause, InputBinding};
use kelva_runtime::rule::FaultRule;

use super::finding::{Findings, Place, Problem};
use super::references::Points;
use super::schema::{File, InputRow, PointRow};

/// How many times the node reads an input within the shortest delay of its rule, at least (fault detection
/// note, "How fresh an input must be").
pub(super) const READS_PER_DELAY: u32 = 3;

/// Checks how the parts of the file fit together.
pub(super) fn check(
    file: &File,
    points: &Points<'_>,
    rule: Option<&FaultRule>,
    limits: &Limits,
    findings: &Findings,
) {
    device_address(file, findings);
    point_addresses(file, findings);
    for entry in file.allow_list.iter().flatten() {
        let object = points.get(entry.value).and_then(|row| row.object.as_ref());
        if object.is_some_and(|object| !object.value.takes_commands) {
            findings.add(&entry.place, Problem::TakesNoCommand);
        }
    }
    let least = shortest_stale_after(limits);
    for stale_after in stale_afters(file) {
        if stale_after.value < least {
            findings.add(&stale_after.place, Problem::NoRoomForAMissedRead(least));
        }
    }
    let inputs = file.rule.as_ref().and_then(|rule| rule.inputs.as_ref());
    if let (Some(rule), Some(inputs)) = (rule, inputs) {
        for row in &inputs.value {
            freshness(row, points, rule, limits, findings);
        }
        bindings(&inputs.value, &inputs.place, points, rule, findings);
    }
}

fn stale_afters(file: &File) -> impl Iterator<Item = &super::section::Found<Duration>> {
    let rows = file.points.iter().flatten();
    rows.filter_map(|row| row.stale_after.as_ref())
}

/// The device is neither the node itself nor all stations at once.
fn device_address(file: &File, findings: &Findings) {
    let (Some(network), Some(device)) = (&file.network, &file.device) else {
        return;
    };
    let Some(address) = &device.address else {
        return;
    };
    let (ip, port) = (*address.value.ip(), address.value.port());
    let is = |of_network: &Option<super::section::Found<_>>, ip| {
        of_network.as_ref().is_some_and(|found| found.value == ip)
    };
    if is(&network.interface, ip) && network.port.as_ref().is_some_and(|own| own.value == port) {
        findings.add(&address.place, Problem::OwnAddress);
    }
    // The loopback interface has no broadcast, and a test names any address of it.
    if is(&network.broadcast, ip) && !ip.is_loopback() {
        findings.add(&address.place, Problem::AddressOfAll);
    }
}

/// No two points are the same property of the same object. Each would show the value of the other, and a
/// command to the one would move both.
fn point_addresses(file: &File, findings: &Findings) {
    let mut lines = BTreeMap::new();
    for row in file.points.iter().flatten() {
        let (Some(object), Some(instance)) = (&row.object, &row.instance) else {
            continue;
        };
        // There is one device, and one property of an object that can be a point.
        match lines.entry((object.value.number, instance.value)) {
            Entry::Vacant(free) => {
                free.insert(instance.place.line);
            }
            Entry::Occupied(first) => {
                findings.add(&instance.place, Problem::DuplicateAddress(*first.get()));
            }
        }
    }
}

/// The shortest stale-after that outlasts one missed read: the time between three reads, and the time that
/// the answer to the third may take.
fn shortest_stale_after(limits: &Limits) -> Duration {
    limits
        .poll_interval
        .saturating_mul(2)
        .saturating_add(limits.request_timeout)
}

/// A fault must not rest on one or two readings that were only held, so an input is read several times
/// within the shortest delay of the rule, and its value does not last as long as that.
///
/// The rule does not say which of its delays stand behind which input. The shortest of all is never
/// longer than that of the input, so it refuses too much and never too little.
fn freshness(
    row: &InputRow,
    points: &Points<'_>,
    rule: &FaultRule,
    limits: &Limits,
    findings: &Findings,
) {
    let (Some(input), Some(point)) = (&row.input, &row.point) else {
        return;
    };
    if !rule.inputs().any(|name| name == input.value) {
        return;
    }
    let stale_after = points
        .get(point.value)
        .and_then(|row| row.stale_after.as_ref());
    let Some(stale_after) = stale_after else {
        return;
    };
    let delay = shortest_delay(rule);
    if !is_fresh_enough(delay, limits.poll_interval, stale_after.value) {
        let problem = Problem::RefreshedTooSlowly {
            input: input.value.clone(),
            delay,
            poll_interval: limits.poll_interval,
        };
        findings.add(&stale_after.place, problem);
    }
}

/// The shortest delay of the rule. For a rule that names none it is zero, which no input is fresh enough
/// for: nobody can say then what its fault would rest on.
fn shortest_delay(rule: &FaultRule) -> Duration {
    let lengths = rule.timers().iter().map(|timer| timer.length);
    lengths.min().unwrap_or_default()
}

fn is_fresh_enough(delay: Duration, poll_interval: Duration, stale_after: Duration) -> bool {
    poll_interval.saturating_mul(READS_PER_DELAY) <= delay && stale_after < delay
}

/// One input of the rule, with a point of the file or with one that stands in for it.
struct Slot {
    point: Point,
    binding: InputBinding,
    /// Where the file names the point. `None` for a stand-in.
    place: Option<Place>,
}

/// Asks the runtime to bind the points to the rule, as the start of the node will, and takes its word for
/// what does not fit.
///
/// The runtime names the first input that does not fit. So that one is told, a point that fits stands in
/// for it, and the runtime is asked again. An input that the passes before this one found something wrong
/// with has a stand-in from the start.
fn bindings(
    rows: &[InputRow],
    section: &Place,
    points: &Points<'_>,
    rule: &FaultRule,
    findings: &Findings,
) {
    let stand_ins = || {
        (0..)
            .filter_map(|at| PointId::mint(UNIX_EPOCH + Duration::from_millis(at), [0; 10]).ok())
            .filter(|id| points.get(*id).is_none())
    };
    let mut slots: Vec<Slot> = rule
        .inputs()
        .zip(stand_ins())
        .map(|(name, stand_in)| {
            let mut named = rows.iter().filter(|row| {
                let input = row.input.as_ref();
                input.is_some_and(|input| input.value == name)
            });
            let found = named.next().and_then(|row| {
                Some(Slot {
                    point: point(points.get(row.point.as_ref()?.value)?)?,
                    binding: binding(row)?,
                    place: Some(row.point.as_ref()?.place.clone()),
                })
            });
            found.unwrap_or_else(|| stand_in_for(name, stand_in, Kind::Boolean))
        })
        .collect();
    // Each slot is refused at most once for its point and once for the kind of its stand-in.
    for _ in 0..=2 * slots.len() {
        // One point can be in two slots, and the table takes it once.
        let table: BTreeMap<PointId, Point> = slots
            .iter()
            .map(|slot| (slot.point.id, slot.point.clone()))
            .collect();
        let table = match Intake::new(table.into_values(), Clock::system(), 0) {
            Ok(intake) => intake.latest_values(),
            Err(error) => return findings.add(section, Problem::UnusablePoint(error)),
        };
        let inputs = slots.iter().map(|slot| slot.binding.clone());
        let Err(error) = rule.bind(inputs, &table) else {
            return;
        };
        let refused = slots
            .iter()
            .position(|slot| slot.binding.input == error.input);
        let (Some(at), Some(stand_in)) = (refused, unused(&slots, stand_ins())) else {
            break;
        };
        let kind = match error.cause {
            BindingCause::WrongKind { input, .. } => input,
            _ => slots[at].point.kind(),
        };
        let fitting = stand_in_for(&error.input, stand_in, kind);
        if let Some(place) = std::mem::replace(&mut slots[at], fitting).place {
            findings.add(&place, Problem::NotBindable(error));
        }
    }
    findings.add(section, Problem::Unfinished);
}

fn unused(slots: &[Slot], mut ids: impl Iterator<Item = PointId>) -> Option<PointId> {
    ids.find(|id| slots.iter().all(|slot| slot.point.id != *id))
}

/// A point that a rule can read for `input`, when its kind is right.
fn stand_in_for(input: &str, id: PointId, kind: Kind) -> Slot {
    let accepts = match kind {
        Kind::Number => Accepts::Number {
            unit: None,
            range: None,
        },
        Kind::Boolean => Accepts::Boolean,
        Kind::Multistate => Accepts::Multistate { range: None },
        Kind::Text => Accepts::Text,
    };
    Slot {
        point: Point {
            id,
            name: FieldText::new(input),
            accepts,
            stale_after: Duration::from_secs(1),
            enabled: true,
        },
        binding: InputBinding::new(input, id),
        place: None,
    }
}

/// The record of a point of the file, when all of it is sound. A point in the file is collected.
pub(super) fn point(row: &PointRow) -> Option<Point> {
    Some(Point {
        id: row.id.as_ref()?.value,
        name: row.name.as_ref()?.value.clone(),
        accepts: row.accepts.clone()?,
        stale_after: row.stale_after.as_ref()?.value,
        enabled: true,
    })
}

/// The record of a binding of the file, when all of it is sound. The age limit and the range are the
/// point's own. The rules that this node runs take no number, so no input has a unit: a point with one is
/// refused when it is bound.
pub(super) fn binding(row: &InputRow) -> Option<InputBinding> {
    let input = &row.input.as_ref()?.value;
    let mut binding = InputBinding::new(input, row.point.as_ref()?.value);
    binding.device_fault = row.device_fault.clone()?;
    binding.out_of_service = row.out_of_service?;
    Some(binding)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn s(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn an_input_is_read_three_times_within_the_delay_and_does_not_last_as_long_as_it() {
        let just = Duration::from_millis(1);
        for (delay, poll_interval, stale_after, expected) in [
            (s(15), s(5), s(14), true),
            (s(15), s(5), s(15) - just, true),
            (s(15), s(5), s(15), false),
            (s(15), s(5) + just, s(14), false),
            (s(15), s(1), s(3), true),
            (s(60), s(20), s(59), true),
            (s(60), s(20), s(60), false),
            // A rule without a delay takes nothing.
            (s(0), s(1), s(3), false),
            (s(0), s(0), s(0), false),
            (s(15), Duration::MAX, s(14), false),
        ] {
            assert_eq!(
                is_fresh_enough(delay, poll_interval, stale_after),
                expected,
                "{delay:?} {poll_interval:?} {stale_after:?}"
            );
        }
    }

    #[test]
    fn a_stale_after_outlasts_one_missed_read_and_the_wait_for_the_next_answer() {
        assert_eq!(shortest_stale_after(&Limits::default()), s(13));
        let limits = Limits {
            poll_interval: s(1),
            request_timeout: Duration::from_millis(500),
            ..Limits::default()
        };
        assert_eq!(shortest_stale_after(&limits), Duration::from_millis(2_500));
    }
}
