//! Whatever is read in whatever order, what a claim says stays true.

use proptest::prelude::*;

use super::*;

/// What can happen to a claim.
#[derive(Clone, Debug)]
enum Event {
    Look(Slots),
    /// The slots that the driver reads before it releases, what the device says, and the slots after that.
    Release(Slots, WriteAnswer, Option<Slots>),
    Lost,
    End,
    EndEarlier,
    Shorten(u64),
}

/// What every slot in use holds.
type Slots = Vec<(u8, Option<f64>)>;

/// The slots of a device. A few values only, so that those of the claims come up often.
fn any_slots() -> impl Strategy<Value = Slots> {
    let held =
        proptest::option::weighted(0.9, proptest::sample::select(vec![18.0, 20.5, 21.0, 55.0]));
    let stronger = proptest::option::of(held.clone());
    let own = proptest::option::weighted(0.8, held);
    (stronger, own).prop_map(|(stronger, own)| {
        let stronger = stronger.map(|held| (3, held));
        stronger
            .into_iter()
            .chain(own.map(|held| (SLOT, held)))
            .collect()
    })
}

fn any_answer() -> impl Strategy<Value = WriteAnswer> {
    let refused = ProtocolError::Bacnet(
        bacnet_types::error::RemoteError::Abort {
            reason: bacnet_types::enums::AbortReason::OTHER,
        }
        .into(),
    );
    prop_oneof![
        3 => Just(WriteAnswer::Accepted),
        3 => Just(WriteAnswer::Nothing),
        1 => Just(WriteAnswer::Refused(refused)),
    ]
}

fn any_event() -> impl Strategy<Value = Event> {
    prop_oneof![
        4 => any_slots().prop_map(Event::Look),
        3 => (any_slots(), any_answer(), proptest::option::of(any_slots()))
            .prop_map(|(before, answer, after)| Event::Release(before, answer, after)),
        1 => Just(Event::Lost),
        1 => Just(Event::End),
        1 => Just(Event::EndEarlier),
        1 => (0..100_u64).prop_map(Event::Shorten),
    ]
}

/// What the node's slot holds, if it is in use.
fn own(slots: &Slots) -> Option<Option<f64>> {
    let own = slots.iter().find(|(slot, _)| *slot == SLOT);
    own.map(|(_, held)| *held)
}

const fn was_seen(claim: &Claim) -> bool {
    matches!(claim.outcome, Outcome::Applied | Outcome::Shadowed { .. })
}

/// Whether `held` is in the slot because of the node, of whose claim this is the newest state. `ours` are the
/// values that it knew of before.
fn is_nodes(held: Option<Option<f64>>, ours: &[f64], claim: &Claim) -> bool {
    let Some(Some(held)) = held else {
        return false;
    };
    // Once its own value was seen there, the one of the claim before is somebody else's.
    let reported = Some(Slot::Holds(Value::Number(held)));
    let is_own = held == 21.0 || claim.write.after == reported;
    ours.contains(&held) && (is_own || !was_seen(claim))
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(1024) })]

    /// A claim is in force only with its value in the slot at the last read. It ends only when the slot does
    /// not hold what the node calls its own, and nothing that was sent for it can land any more. Its outcome
    /// never changes once it is known, its end is never taken back, and its time never grows.
    #[test]
    fn no_order_of_events_breaks_what_a_claim_says(
        before in proptest::sample::select(vec![None, Some(18.0), Some(21.0)]),
        answer in any_answer(),
        read_back in proptest::option::of(any_slots()),
        events in proptest::collection::vec((any_event(), 0..8_u32), 1..12),
    ) {
        let mut time = 11 * MINUTE;
        let earlier = before.map(|held| in_force(1, held).claim);
        let slots: Slots = before.map(|held| (SLOT, Some(held))).into_iter().collect();
        let write = Report {
            before: levels_at(time, &slots),
            taken: true,
            answer,
            after: read_back.as_ref().map(|slots| levels_at(time, slots)).ok_or(CallError::NoAnswer),
        };
        let is_refused = matches!(answer, WriteAnswer::Refused(_));
        let (step, _) = Held::new(claim(2), earlier, first_run()).written(&write, IN_FLIGHT, after(time));
        // It may have failed at once.
        let Some(mut held) = step else { return Ok(()) };
        let until = time + IN_FLIGHT;
        let proves_landing = |slots: &Slots| own(slots) == Some(Some(21.0)) && before != Some(21.0);
        let mut has_landed = read_back.as_ref().is_some_and(proves_landing);
        // Until when a release may empty the slot that nobody saw.
        let mut may_empty_until = Duration::ZERO;
        for (event, seconds) in events {
            time += seconds * MINUTE / 60;
            let now = after(time);
            let was = held.clone();
            let ours = numbers(&held.ours());
            let (next, changed, read) = match event {
                Event::Look(slots) => {
                    // What is to end is never only looked at.
                    if held.is_ending() {
                        continue;
                    }
                    has_landed |= proves_landing(&slots);
                    let (next, changed) = held.looked(&levels_at(time, &slots), now);
                    (next, changed, Some(slots))
                }
                Event::Release(slots, answer, last) => {
                    // The driver sends nothing unless the slot is the node's.
                    held.end(EndCause::Released, None, None, now);
                    has_landed |= proves_landing(&slots);
                    let seen = levels_at(time, &slots);
                    let mut sent = None;
                    let (result, read) = match own(&slots) {
                        None => (Err(NotSent::SlotEmpty(seen)), Some(slots)),
                        Some(Some(value)) if ours.contains(&value) => {
                            sent = Some((answer, last.clone()));
                            let report = Report {
                                before: seen,
                                taken: true,
                                answer,
                                after: last
                                    .as_ref()
                                    .map(|slots| levels_at(time, slots))
                                    .ok_or(CallError::NoAnswer),
                            };
                            (Ok(report), last)
                        }
                        Some(_) => (Err(NotSent::SlotTaken(seen)), Some(slots)),
                    };
                    has_landed |= read.as_ref().is_some_and(proves_landing);
                    let was_sent = held.claim.release.sent;
                    let (next, changed) = held.released(result, was_sent, IN_FLIGHT, now);
                    let claim = changed.iter().find(|claim| claim.id == was.claim.id).unwrap();
                    let is_done = match sent {
                        None | Some((WriteAnswer::Refused(_), _)) => true,
                        Some((WriteAnswer::Nothing, _) | (_, None)) => false,
                        Some((WriteAnswer::Accepted, Some(last))) => {
                            !is_nodes(own(&last), &ours, claim)
                        }
                    };
                    if !is_done {
                        may_empty_until = time + IN_FLIGHT;
                    }
                    (next, changed, read)
                }
                Event::Lost => {
                    held.lost();
                    (Some(held), Vec::new(), None)
                }
                Event::End => {
                    held.end(EndCause::Expired, None, None, now);
                    (Some(held), Vec::new(), None)
                }
                Event::EndEarlier => {
                    let row = held.end_earlier(claim(1).id, person(), None, now);
                    (Some(held), row.into_iter().filter_map(|(_, row)| row).collect(), None)
                }
                Event::Shorten(seconds) => {
                    let changed = held.shorten(Duration::from_secs(seconds), now.monotonic());
                    (Some(held), changed, None)
                }
            };
            let own = read.as_ref().map(own);
            for claim in &changed {
                if let ClaimState::Over(cause) = claim.state && claim.id == was.claim.id {
                    // Either the slot holds nothing of the node, or the earlier claim has it again.
                    let is_ours = own.is_some_and(|own| is_nodes(own, &ours, claim));
                    let is_earlier = next.as_ref().is_some_and(|next| next.claim.id != claim.id);
                    prop_assert!(!is_ours || is_earlier, "{cause:?}");
                    // Nothing is on its way any more: the very value that was sent was seen in a slot that did not
                    // hold the same before, or it is too late for it.
                    if claim.id == super::claim(2).id {
                        prop_assert!(has_landed || is_refused || time >= until, "{claim:?}");
                    }
                    prop_assert!(time >= may_empty_until, "{claim:?}");
                }
            }
            let Some(next) = next else {
                prop_assert!(changed.iter().any(|claim| claim.id == was.claim.id && !claim.is_open()));
                break;
            };
            if next.is_in_force() && next.claim.state != was.claim.state {
                prop_assert!(numbers(&next.ours()).contains(&own.unwrap().unwrap().unwrap()));
            }
            if next.claim.id == was.claim.id {
                if was.claim.outcome != Outcome::Unknown {
                    prop_assert_eq!(&next.claim.outcome, &was.claim.outcome);
                    prop_assert_eq!(&next.claim.write, &was.claim.write);
                }
                let left = |held: &Held| held.claim.hold.as_ref().unwrap().ends;
                prop_assert!(left(&next) <= left(&was));
                prop_assert!(was.claim.ending.is_none() || next.claim.ending == was.claim.ending);
            } else if let Some(end) = &was.earlier.as_ref().unwrap().ending {
                // Whoever ended the earlier claim did so for good.
                prop_assert_eq!(next.claim.ending.as_ref(), Some(end));
                prop_assert!(next.is_ending() && !next.is_in_force());
            }
            held = next;
        }
    }
}
