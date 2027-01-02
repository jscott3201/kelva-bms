//! The third pass: the parts of the file, or of the rows of a site, fit together, and the crates that will take them do.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::Clock;
use kelva_base::id::PointId;
use kelva_drivers::bacnet::Limits;
use kelva_points::point::{Accepts, Kind, Point};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;
use kelva_runtime::binding::{BindingCause, InputBinding};
use kelva_runtime::rule::{FaultRule, Timer};

use super::finding::{At, Findings, Problem};
use super::references::Points;
use super::schema::{InputRow, PointRow, Things};
use super::section::Found;

/// How many times the node reads an input within the shortest delay of its rule, at least (fault detection
/// note, "How fresh an input must be").
pub(super) const READS_PER_DELAY: u32 = 3;

/// Checks how the parts fit together.
pub(super) fn check(
    file: &Things,
    points: &Points<'_>,
    rule: Option<&FaultRule>,
    limits: &Limits,
    findings: &Findings,
) {
    addresses(file, findings);
    point_addresses(file, findings);
    for entry in file.allow_list.iter().flatten() {
        // A start refuses each of these too, and nothing that the node wrote before ends while it does not
        // start. Every other point can be written: its range is finite, and no point of the file is disabled.
        let row = points.get(entry.value);
        let object = row.and_then(|row| Some(row.object.as_ref()?.value));
        if object.is_some_and(|object| !object.takes_commands) {
            findings.add(&entry.place, Problem::TakesNoCommand);
        } else if object.is_some_and(|object| object.kind == Kind::Text) {
            findings.add(&entry.place, Problem::TextTakesNoCommand);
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
        for (input, stale_after) in bindings(&inputs.value, &inputs.place, points, rule, findings) {
            freshness(input, stale_after, rule, limits, findings);
        }
    }
}

fn stale_afters(file: &Things) -> impl Iterator<Item = &Found<Duration>> {
    let rows = file.points.iter().flatten();
    rows.filter_map(|row| row.stale_after.as_ref())
}

/// The node, the broadcast and the device have an address each, and all of them are on the loopback
/// interface or none is. That interface needs no broadcast address, so only the port of the device has to
/// differ from the node's there.
fn addresses(file: &Things, findings: &Findings) {
    let network = file.network.as_ref();
    let interface = network.and_then(|network| network.interface.as_ref());
    let broadcast = network.and_then(|network| network.broadcast.as_ref());
    let device = file.device.as_ref().and_then(|it| it.address.as_ref());
    let given: Vec<(Ipv4Addr, &At)> = [
        interface.map(|found| (found.value, &found.place)),
        broadcast.map(|found| (found.value, &found.place)),
        device.map(|found| (*found.value.ip(), &found.place)),
    ]
    .into_iter()
    .flatten()
    .collect();

    let loopback = given.iter().filter(|(ip, _)| ip.is_loopback()).count();
    if loopback != 0 && loopback != given.len() {
        // The one that differs from the others.
        let mut places = given.iter();
        if let Some((_, place)) = places.find(|(ip, _)| ip.is_loopback() == (loopback == 1)) {
            findings.add(*place, Problem::OnlySomeLoopback);
        }
    }
    for (at, (ip, place)) in given.iter().enumerate() {
        let first = given[..at].iter().find(|(earlier, _)| earlier == ip);
        if let Some((_, first)) = first
            && !ip.is_loopback()
        {
            findings.add(*place, Problem::SameAddress((*first).clone()));
        }
    }
    let port = network.and_then(|network| network.port.as_ref());
    if let (Some(interface), Some(port), Some(device)) = (interface, port, device)
        && interface.value.is_loopback()
        && device.value == SocketAddrV4::new(interface.value, port.value)
    {
        findings.add(&device.place, Problem::SameAddress(interface.place.clone()));
    }
}

/// No two points are the same property of the same object. Each would show the value of the other, and a
/// command to the one would move both.
fn point_addresses(file: &Things, findings: &Findings) {
    let mut places = BTreeMap::new();
    for row in file.points.iter().flatten() {
        let (Some(object), Some(instance)) = (&row.object, &row.instance) else {
            continue;
        };
        // There is one device, and one property of an object that can be a point.
        match places.entry((object.value.number, instance.value)) {
            Entry::Vacant(free) => {
                free.insert(&instance.place);
            }
            Entry::Occupied(first) => {
                findings.add(
                    &instance.place,
                    Problem::DuplicateAddress((*first.get()).clone()),
                );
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
    input: String,
    stale_after: &Found<Duration>,
    rule: &FaultRule,
    limits: &Limits,
    findings: &Findings,
) {
    let delay = shortest_delay(rule.timers());
    if !is_fresh_enough(delay, limits.poll_interval, stale_after.value) {
        let problem = Problem::RefreshedTooSlowly {
            input,
            delay,
            poll_interval: limits.poll_interval,
        };
        findings.add(&stale_after.place, problem);
    }
}

/// The shortest delay of a rule. For a rule that names none it is zero, which no input is fresh enough
/// for: nobody can say then what its fault would rest on.
fn shortest_delay(timers: &[Timer]) -> Duration {
    let lengths = timers.iter().map(|timer| timer.length);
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
    place: Option<At>,
}

/// Asks the runtime to bind the points to the rule, as the start of the node will, and takes its word for
/// what does not fit.
///
/// The runtime names the first input that does not fit. So that one is told, a point that fits stands in
/// for it, and the runtime is asked again. An input without a point of a known kind has a stand-in from the
/// start.
///
/// Gives each input whose point fits, with the stale-after of that point.
fn bindings<'f>(
    rows: &[InputRow],
    section: &At,
    points: &Points<'f>,
    rule: &FaultRule,
    findings: &Findings,
) -> Vec<(String, &'f Found<Duration>)> {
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
            let found = named.next().and_then(|row| slot(row, points));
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
        #[expect(
            clippy::disallowed_methods,
            reason = "the table is asked for the kinds of its points alone, and nothing reads this clock"
        )]
        let clock = Clock::system();
        let table = match Intake::new(table.into_values(), clock, 0) {
            Ok(intake) => intake.latest_values(),
            Err(error) => {
                findings.add(section, Problem::UnusablePoint(error));
                return Vec::new();
            }
        };
        let inputs = slots.iter().map(|slot| slot.binding.clone());
        let Err(error) = rule.bind(inputs, &table) else {
            let fitting = slots.into_iter().filter(|slot| slot.place.is_some());
            let with_age = fitting.filter_map(|slot| {
                let stale_after = points.get(slot.point.id)?.stale_after.as_ref()?;
                Some((slot.binding.input, stale_after))
            });
            return with_age.collect();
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
    Vec::new()
}

/// The point that the file names for an input, when its kind is known. What else is wrong with the two has
/// been told, and a value that is sure to fit is in its place.
fn slot(row: &InputRow, points: &Points<'_>) -> Option<Slot> {
    let (input, named) = (row.input.as_ref()?, row.point.as_ref()?);
    let found = points.get(named.value)?;
    let mut fitting = stand_in_for(&input.value, named.value, Kind::Boolean);
    fitting.point.accepts = found.accepts.clone()?;
    Some(Slot {
        point: point(found).unwrap_or(fitting.point),
        binding: binding(row).unwrap_or(fitting.binding),
        place: Some(named.place.clone()),
    })
}

fn unused(slots: &[Slot], mut ids: impl Iterator<Item = PointId>) -> Option<PointId> {
    ids.find(|id| slots.iter().all(|slot| slot.point.id != *id))
}

/// A point that a rule can read for `input`, when its kind is right.
fn stand_in_for(input: &str, id: PointId, kind: Kind) -> Slot {
    let accepts = match kind {
        Kind::Number => Accepts::Number {
            unit: None,
            unit_is_stated: false,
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
    fn the_shortest_delay_of_a_rule_decides_in_whatever_order_it_names_them() {
        let timers = |lengths: &[u64]| -> Vec<Timer> {
            let timer = |&length| Timer {
                name: format!("{length} seconds"),
                length: s(length),
            };
            lengths.iter().map(timer).collect()
        };
        assert_eq!(shortest_delay(&timers(&[15, 60])), s(15));
        assert_eq!(shortest_delay(&timers(&[60, 15])), s(15));
        // Nothing is fresh enough for a rule that names none.
        assert_eq!(shortest_delay(&timers(&[])), s(0));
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
