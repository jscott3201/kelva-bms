//! What a row says, and what the node does with one that it has not written.

use proptest::option;
use proptest::prelude::*;

use super::*;
use crate::command::request::LONGEST_LEASE;

#[test]
fn what_a_device_reports_as_no_number_is_read_back_to_the_last_bit() {
    let connection = Connection::open_in_memory().unwrap();
    connection.execute_batch(SHAPE.table).unwrap();
    for (_, index) in SHAPE.indexes {
        connection.execute_batch(index).unwrap();
    }
    for bits in [0x7FF8_0000_0000_0001, 0xFFF8_0000_0000_0000_u64] {
        let mut claim = claim(1, 1);
        claim.write.after = Some(Slot::Holds(Value::Number(f64::from_bits(bits))));
        row::put(&connection, &claim).unwrap();
        let found = find(&connection, row::SELECT_BY_ID, &claim.id.to_string());
        let found = found.unwrap().unwrap().write.after;
        let Some(Slot::Holds(Value::Number(found))) = found else {
            panic!("{found:?}");
        };
        assert_eq!(found.to_bits(), bits);
    }
}

/// What the ledger of `store` has after a start: the claims that are taken up, and the rows that are not.
fn started(store: &Store) -> (Vec<Opened>, Vec<UnreadableClaim>) {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH).clock();
    let (ledger, open) = Ledger::open(store, clock, Heartbeat::default()).unwrap();
    (open, ledger.view().unreadable_claims().to_vec())
}

/// What can be read of the row of [`claim`] with the number 1 on the point 1.
fn whole(column: &'static str) -> UnreadableClaim {
    let claim = claim(1, 1);
    UnreadableClaim {
        row: 1,
        column,
        claim: Some(claim.id),
        point: Some(claim.point),
        level: Some(Level::Operator),
        slot: Some(8),
        place: Some(FieldText::new("bacnet:1001/2:1/85")),
        ends_at: Some(UNIX_EPOCH + Duration::from_secs(60)),
    }
}

/// Starts with two claims, after somebody has changed the row of the first. The table refuses some changes itself, and the
/// first value is whether it took this one.
fn start(change: &str) -> (bool, (Vec<Opened>, Vec<UnreadableClaim>)) {
    let folder = Folder::new();
    let store = folder.store();
    let mut writer = store.writer(&[SHAPE]).unwrap();
    let rows = writer.change(|change| {
        row::put(change, &claim(1, 1))?;
        row::put(change, &claim(2, 2))
    });
    rows.unwrap();
    let change = format!("UPDATE points_claim SET {change} WHERE sequence = 1");
    let changed = writer.change::<_, StoreError>(|all| Ok(all.execute(&change, [])?));
    (changed.is_ok(), started(&store))
}

/// BACnet has the priorities from 1 to 16, and the API promises no other.
#[test]
fn a_claim_that_is_shadowed_by_a_priority_that_there_is_not_cannot_be_read() {
    for (what, column) in [
        ("outcome", "outcome_shadowed_by"),
        ("state", "state_shadowed_by"),
    ] {
        let by = |priority: u8| start(&format!("{what} = 'shadowed', {column} = {priority}"));
        for priority in [0, 17, 255] {
            let (is_changed, (open, unreadable)) = by(priority);
            assert!(is_changed, "{column} {priority}");
            assert_eq!(unreadable, [whole(column)], "{priority}");
            assert_eq!(open, [(claim(2, 2), None)], "{column} {priority}");
        }
        for by_priority in [1, 16] {
            let (_, (open, unreadable)) = by(by_priority);
            assert_eq!((open.len(), unreadable), (2, Vec::new()), "{column}");
            let claim = &open[0].0;
            let found = match (what, claim.outcome.clone(), claim.state) {
                ("outcome", Outcome::Shadowed { by }, _) => by,
                ("state", _, ClaimState::Shadowed { by }) => by,
                other => panic!("{other:?}"),
            };
            assert_eq!(found, by_priority, "{column}");
        }
    }
}

#[test]
fn a_row_that_cannot_be_read_is_listed_with_what_it_says_and_the_others_are_taken_up() {
    let length = LONGEST_LEASE.as_nanos();
    let longest = format!("length_ns = {length}");
    let too_long = format!("length_ns = {}", length + 1);
    let end = |length| UNIX_EPOCH.checked_add(length);
    let cases = [
        ("value = '21'", whole("value")),
        ("sent_value = 'number:'", whole("sent_value")),
        // It would not be known which one.
        ("sent_value = 'number:NaN'", whole("sent_value")),
        // This one is a number.
        ("sent_value = 'bits:3ff0000000000000'", whole("sent_value")),
        ("ends_boot_ns = -5", whole("ends_boot_ns")),
        ("ends_in_boot = ''", whole("ends_in_boot")),
        ("write_after = 'full'", whole("write_after")),
        ("write_answer = 'maybe'", whole("write_answer")),
        ("unit = 'DEG_C'", whole("scale")),
        ("writer = ''", whole("writer")),
        ("replaces = 'cl_no'", whole("replaces")),
        ("state = 'shadowed'", whole("state_shadowed_by")),
        ("outcome = 'failed'", whole("outcome_code")),
        (
            "asked_length_ns = 1, asked_end_utc_us = 1",
            whole("asked_end_utc_us"),
        ),
        (
            "claim = 'cl_no'",
            UnreadableClaim {
                claim: None,
                ..whole("claim")
            },
        ),
        (
            "point = ''",
            UnreadableClaim {
                point: None,
                ..whole("point")
            },
        ),
        (
            "level = 'boss'",
            UnreadableClaim {
                level: None,
                ..whole("level")
            },
        ),
        (
            "length_ns = NULL",
            UnreadableClaim {
                ends_at: None,
                ..whole("length_ns")
            },
        ),
        (
            "length_ns = -1",
            UnreadableClaim {
                ends_at: None,
                ..whole("length_ns")
            },
        ),
        // No claim is made that lasts longer.
        (
            &too_long,
            UnreadableClaim {
                ends_at: end(LONGEST_LEASE + Duration::from_nanos(1)),
                ..whole("length_ns")
            },
        ),
        (
            "unit = 'X', ends_utc_us = 7000000",
            UnreadableClaim {
                ends_at: end(Duration::from_secs(7)),
                ..whole("unit")
            },
        ),
        // Somebody else's text stays one line that can be shown.
        (
            "value = '', place = 'a' || char(10) || 'b'",
            UnreadableClaim {
                place: Some(FieldText::new("a\u{FFFD}b")),
                ..whole("value")
            },
        ),
    ];
    for (damage, expected) in cases {
        let (is_changed, (open, unreadable)) = start(damage);
        assert!(is_changed, "{damage}");
        assert_eq!(unreadable, [expected], "{damage}");
        assert_eq!(open, [(claim(2, 2), None)], "{damage}");
    }
    let (_, (open, unreadable)) = start(&longest);
    assert_eq!((open.len(), unreadable), (2, Vec::new()));
    for impossible in [
        "state = 'running'",
        "slot = 0",
        "slot = NULL",
        "place = NULL",
        "ends_boot_ns = NULL",
        "state = 'refused'",
        "state = 'over'",
        "state = 'ending'",
        "outcome = 'refused'",
        "write_sent = 'maybe'",
        "clock_trusted = 2",
        // The one that the other row has.
        "point = (SELECT point FROM points_claim WHERE sequence = 2)",
    ] {
        let (is_changed, (open, _)) = start(impossible);
        assert_eq!((is_changed, open.len()), (false, 2), "{impossible}");
    }
}

/// The claims on one slot: the one with the number 1, and the one that took its place.
fn one_after_the_other() -> [Claim; 2] {
    let first = Claim {
        state: ClaimState::Over(EndCause::Replaced),
        over_at: Some(UNIX_EPOCH),
        ..claim(1, 1)
    };
    let later = Claim {
        replaces: Some(first.id),
        ..claim(2, 1)
    };
    [first, later]
}

#[test]
fn a_claim_is_taken_up_with_the_one_before_unless_its_own_value_was_seen() {
    let start = |claims: &[Claim], change: &str| {
        let folder = Folder::new();
        let store = folder.store();
        let mut writer = store.writer(&[SHAPE]).unwrap();
        let stored = writer.change::<_, StoreError>(|all| {
            claims.iter().try_for_each(|claim| row::put(all, claim))?;
            Ok(all.execute_batch(change)?)
        });
        stored.unwrap();
        started(&store)
    };
    let [first, later] = one_after_the_other();
    let both = [first.clone(), later.clone()];
    let with_first = (vec![(later.clone(), Some(first))], Vec::new());
    assert_eq!(start(&both, ""), with_first);
    // Its value may be in the slot also after the write of the later one has failed.
    for (outcome, is_with_first) in [
        (Outcome::Applied, false),
        (Outcome::Shadowed { by: 5 }, false),
        (
            Outcome::Failed(Failed {
                cause: EndCause::WriteFailed,
                text: String::new(),
            }),
            true,
        ),
    ] {
        let claims = [
            both[0].clone(),
            Claim {
                outcome,
                ..later.clone()
            },
        ];
        let (open, unreadable) = start(&claims, "");
        assert_eq!((open[0].1.is_some(), unreadable), (is_with_first, vec![]));
    }

    // What the one before has left is not known, and the later one ends in time all the same.
    let damage = "UPDATE points_claim SET unit = 'X' WHERE sequence = 1";
    let alone = (vec![(later.clone(), None)], vec![whole("unit")]);
    assert_eq!(start(&both, damage), alone);

    // It names a claim whose place it cannot have taken, or none.
    let rest = UnreadableClaim {
        claim: Some(later.id),
        ..whole("replaces")
    };
    let other = claim(7, 7).id;
    for damage in [
        "over_cause = 'released'",
        "slot = 9",
        "place = 'bacnet:1001/2:2/85'",
        "point = ''",
        &format!("claim = '{other}'"),
    ] {
        let is_unreadable = damage.starts_with("point");
        let damage = format!("UPDATE points_claim SET {damage} WHERE sequence = 1");
        let (open, unreadable) = start(&both, &damage);
        let expected = if is_unreadable {
            UnreadableClaim {
                point: None,
                ..whole("point")
            }
        } else {
            UnreadableClaim {
                row: 2,
                ..rest.clone()
            }
        };
        assert_eq!(unreadable, [expected], "{damage}");
        // What it wrote itself is known all the same when the other row is not there.
        let is_alone = is_unreadable || damage.contains("SET claim");
        let expected = is_alone.then(|| (later.clone(), None));
        assert_eq!(open, Vec::from_iter(expected), "{damage}");
    }
}

/// The index refuses that. A file that was repaired by hand may have it all the same.
#[test]
fn the_first_of_two_open_claims_on_a_point_is_taken_up_and_the_other_is_listed() {
    let mut connection = Connection::open_in_memory().unwrap();
    connection.execute_batch(SHAPE.table).unwrap();
    let second = Claim {
        level: Level::Demand,
        ..claim(2, 1)
    };
    for claim in [claim(1, 1), claim(3, 3), second.clone()] {
        let names = "CREATE UNIQUE INDEX IF NOT EXISTS ids ON points_claim (claim)";
        connection.execute_batch(names).unwrap();
        row::put(&connection, &claim).unwrap();
    }
    let moment = connection.transaction().unwrap();
    let (open, unreadable) = open_claims(&moment).unwrap();
    assert_eq!(open, [(claim(1, 1), None), (claim(3, 3), None)]);
    let expected = UnreadableClaim {
        row: 3,
        claim: Some(second.id),
        level: Some(Level::Demand),
        ..whole("point")
    };
    assert_eq!(unreadable, [expected]);
}

fn any_text() -> impl Strategy<Value = FieldText> {
    any::<String>().prop_map(|text| FieldText::new(FieldText::new(&text).as_str()))
}

fn any_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<f64>().prop_map(Value::Number),
        Just(Value::Number(f64::INFINITY)),
        any::<bool>().prop_map(Value::Boolean),
        any::<u64>().prop_map(Value::Multistate),
        any_text().prop_map(Value::Text),
    ]
}

fn any_time() -> impl Strategy<Value = SystemTime> {
    let micros = -4_000_000_000_000_000_i64..4_000_000_000_000_000;
    micros.prop_map(|micros| {
        let distance = Duration::from_micros(micros.unsigned_abs());
        if micros < 0 {
            UNIX_EPOCH - distance
        } else {
            UNIX_EPOCH + distance
        }
    })
}

fn any_length() -> impl Strategy<Value = Duration> {
    (0..=i64::MAX.unsigned_abs()).prop_map(Duration::from_nanos)
}

fn any_lease() -> impl Strategy<Value = Duration> {
    let longest = u64::try_from(LONGEST_LEASE.as_nanos()).unwrap();
    (0..=longest).prop_map(Duration::from_nanos)
}

fn any_slot() -> impl Strategy<Value = Slot> {
    prop_oneof![
        Just(Slot::Empty),
        Just(Slot::Unreadable),
        any_value().prop_map(Slot::Holds),
    ]
}

fn any_attempt() -> impl Strategy<Value = Attempt> {
    let answer = prop_oneof![
        Just(Answered::Accepted),
        Just(Answered::Nothing),
        any::<String>().prop_map(Answered::Refused),
    ];
    (
        proptest::sample::select(Sent::ALL.to_vec()),
        option::of(answer),
        option::of(any_slot()),
        option::of(any_slot()),
        option::of(1..=16_u8),
    )
        .prop_map(|(sent, answer, before, after, in_control)| Attempt {
            sent,
            answer,
            before,
            after,
            in_control,
        })
}

/// What is the same in every claim, whatever became of it.
fn any_claim() -> impl Strategy<Value = Claim> {
    let cause = || proptest::sample::select(EndCause::ALL.to_vec());
    let rule = proptest::sample::select(Refusal::ALL.to_vec());
    let outcome_and_state = prop_oneof![
        (rule, any::<String>()).prop_map(|(rule, text)| {
            let refused = Outcome::Refused(Refused {
                rule,
                text,
                try_again_in: None,
                altered_table: None,
            });
            (refused, ClaimState::Refused)
        }),
        (cause(), any::<String>(), cause()).prop_map(|(cause, text, over)| {
            let failed = Outcome::Failed(Failed { cause, text });
            (failed, ClaimState::Over(over))
        }),
        (1..=16_u8, 1..=16_u8).prop_map(|(was, is)| {
            (
                Outcome::Shadowed { by: was },
                ClaimState::Shadowed { by: is },
            )
        }),
        Just((Outcome::Unknown, ClaimState::Pending)),
        Just((Outcome::Applied, ClaimState::Unconfirmed)),
        Just((Outcome::Applied, ClaimState::Applied)),
        any::<bool>()
            .prop_map(|is_abandoned| (Outcome::Applied, ClaimState::Ending { is_abandoned })),
    ];
    let asked_end = prop_oneof![
        Just(AskedEnd::Default),
        any_length().prop_map(AskedEnd::After),
        any_time().prop_map(AskedEnd::At),
    ];
    let unit = option::of(prop_oneof![Just(Scale::Absolute), Just(Scale::Difference)]);
    let ending = (cause(), any_time(), any::<bool>(), option::of(any_text())).prop_map(
        |(cause, at, is_a_person, reason)| Ending {
            cause,
            at,
            by: is_a_person.then(writer),
            reason,
        },
    );
    let boots = proptest::sample::select(vec!["first", "second", "a-run-of-the-machine"]);
    let under_way = (any_length(), any_length(), boots).prop_map(|(spent, seen, boot)| UnderWay {
        spent,
        seen: MonotonicTime::from_origin(seen),
        boot: BootId::new(boot).unwrap(),
    });
    let ending = (ending, under_way);
    let basics = (any_value(), unit, any_text(), asked_end, any::<bool>());
    let times = (
        any_time(),
        any_length(),
        any_lease(),
        option::of(any_time()),
    );
    (
        outcome_and_state,
        basics,
        times,
        any_attempt(),
        any_attempt(),
        ending,
        any_value(),
        any::<u32>(),
        proptest::sample::select(Level::ALL.to_vec()),
    )
        .prop_map(
            |(stands, basics, times, write, release, ending, sent, tries, level)| {
                let (outcome, state) = stands;
                let (value, scale, reason, asked_end, clock_was_trusted) = basics;
                let (time, instant, length, ends_at) = times;
                let mut claim = claim(1, 1);
                let needs_an_ending = matches!(state, ClaimState::Ending { .. });
                let (ending, under_way) = ending;
                let has_an_ending = needs_an_ending || tries % 2 == 0;
                claim.ending = has_an_ending.then_some(ending);
                claim.under_way = has_an_ending.then_some(under_way);
                claim.value = value;
                claim.level = level;
                claim.unit = scale.map(|scale| PointUnit {
                    unit: Unit::DegreesCelsius,
                    scale,
                });
                claim.reason = reason;
                claim.asked_end = asked_end;
                claim.made.at = time;
                claim.made.on_boot_clock = MonotonicTime::from_origin(instant);
                claim.made.clock_was_trusted = clock_was_trusted;
                let hold = claim.hold.as_mut().unwrap();
                hold.sent = sent;
                hold.length = length;
                hold.ends_at = ends_at;
                if state == ClaimState::Refused && tries % 3 == 0 {
                    claim.hold = None;
                }
                claim.over_at = matches!(state, ClaimState::Over(_)).then_some(time);
                claim.replaces =
                    (tries % 5 == 0).then(|| ClaimId::mint(UNIX_EPOCH, [2; 10]).unwrap());
                claim.outcome = outcome;
                claim.state = state;
                claim.write = write;
                claim.release = release;
                claim.release_tries = tries;
                claim
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn every_claim_is_read_back_as_it_was_stored(first in any_claim(), then in any_claim()) {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(SHAPE.table).unwrap();
        for (_, index) in SHAPE.indexes {
            connection.execute_batch(index).unwrap();
        }
        // The second goes over the first, whatever that was.
        for claim in [first, then] {
            row::put(&connection, &claim).unwrap();
            let found = find(&connection, row::SELECT_BY_ID, &claim.id.to_string());
            prop_assert_eq!(found, Ok(Some(claim)));
        }
        let rows = "SELECT count(*) FROM points_claim";
        let rows: i64 = connection.query_row(rows, [], |row| row.get(0)).unwrap();
        prop_assert_eq!(rows, 1);
    }

    #[test]
    fn a_request_is_the_same_only_if_it_asks_for_the_same(claim in any_claim(), other in any_claim()) {
        let request = |claim: &Claim| WriteRequest {
            key: RequestKey::new("any").unwrap(),
            writer: claim.writer.clone(),
            point: claim.point,
            level: claim.level,
            value: claim.value.clone(),
            unit: claim.unit,
            reason: claim.reason.clone(),
            end: claim.asked_end,
        };
        prop_assert!(is_same_request(&claim, &request(&claim)));
        let asks_the_same = request(&claim) == request(&other);
        prop_assert_eq!(is_same_request(&claim, &request(&other)), asks_the_same);
    }
}

#[test]
fn a_request_for_what_is_no_number_is_the_same_as_itself() {
    let mut claim = claim(1, 1);
    claim.value = Value::Number(f64::NAN);
    claim.asked_end = normal_end(AskedEnd::After(Duration::MAX));
    let request = WriteRequest {
        key: RequestKey::new("any").unwrap(),
        writer: claim.writer.clone(),
        point: claim.point,
        level: claim.level,
        value: Value::Number(f64::NAN),
        unit: None,
        reason: claim.reason.clone(),
        end: AskedEnd::After(Duration::MAX),
    };
    assert!(is_same_request(&claim, &request));
}
