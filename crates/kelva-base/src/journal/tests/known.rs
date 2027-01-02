//! Two entries whose bytes and hashes were worked out outside of this code, from the text of the note alone. A checker
//! outside the node has to find the same.
//!
//! What stands here never changes: the entries that a site has are hashed this way.

use super::*;

/// The bytes of an entry in which some values are missing, the time is before 1970, a text is beyond ASCII and two
/// ids are given in the wrong order. In hexadecimal.
const REFUSED: &[&str] = &[
    "0100000000000000080000000000000001", // sequence
    "0100000000000000200000000000000000000000000000000000000000000000000000000000000000", // previous_hash
    "010000000000000008fffffffffff85ee0", // at_utc_us
    "0100000000000000080000000000000001", // recorded_late
    "0100000000000000080000000000000000", // clock_trusted
    "0100000000000000080000000000000007", // start
    "010000000000000006626f6f742d31",     // boot
    "0100000000000000080000000059682f00", // boot_ns
    "00",                                 // source_utc_us
    "010000000000000014626173652e6578616d706c652e72656675736564", // kind
    "01000000000000000e706f696e74732e636f6d6d616e64", // operation
    "010000000000000006706572736f6e",     // actor_kind
    "00",                                 // actor
    "0100000000000000135a6fc3ab204dc3bc6c6c657220e69db1e4baac", // actor_name
    "00",                                 // actor_sponsor
    "00",                                 // actor_session
    "01000000000000000473697465",         // actor_origin
    "01000000000000000f676976656e5f62795f63616c6c6572", // actor_known
    "01000000000000001d70745f3030303030303030303030343067323038313034306732303831", // subject
    "010000000000000005706f696e74",       // subject_kind
    "01000000000000000772656675736564",   // outcome
    "01000000000000000c6f75745f6f665f72616e6765", // reason
    "01000000000000001c7b2261736b6564223a32312e352c226e6f7465223a2253c3bc64227d", // body
    "0000000000000002",                   // number of side rows
    "01000000000000001d64765f303030303030303030303063316736307233306331673630723301000000000000000c6669656c645f646576696365", // dv_00000000000c1g60r30c1g60r3
    "01000000000000001d65715f303030303030303030303038313034306732303831303430673201000000000000000965717569706d656e74", // eq_0000000000081040g2081040g2
];

const HASH_OF_REFUSED: &str = "242777415fd5da972ffe0d9a5c86a58013a398683cfae7594eb74af59f23611e";

/// The bytes of the entry after it, in which everything is missing that may be, but for the time of the source.
const SEEN: &[&str] = &[
    "0100000000000000080000000000000002", // sequence
    "010000000000000020242777415fd5da972ffe0d9a5c86a58013a398683cfae7594eb74af59f23611e", // previous_hash
    "010000000000000008fffffffffff85ee0", // at_utc_us
    "0100000000000000080000000000000000", // recorded_late
    "0100000000000000080000000000000000", // clock_trusted
    "00",                                 // start
    "010000000000000006626f6f742d31",     // boot
    "0100000000000000080000000059682f00", // boot_ns
    "010000000000000008000662fd75a10a01", // source_utc_us
    "010000000000000011626173652e6578616d706c652e7365656e", // kind
    "00",                                 // operation
    "01000000000000000d61745f7468655f646576696365", // actor_kind
    "00",                                 // actor
    "00",                                 // actor_name
    "00",                                 // actor_sponsor
    "00",                                 // actor_session
    "00",                                 // actor_origin
    "00",                                 // actor_known
    "01000000000000001d64765f3030303030303030303030633167363072333063316736307233", // subject
    "01000000000000000c6669656c645f646576696365", // subject_kind
    "00",                                 // outcome
    "00",                                 // reason
    "0100000000000000027b7d",             // body
    "0000000000000000",                   // number of side rows
];

const HASH_OF_SEEN: &str = "00e652e6398a141a1618074f2aedc0d1111a8b513eda987c79d260d6f2c1e04f";

/// Half a second before 1970, one and a half seconds after the machine started.
fn stamps_before_1970(start: Option<u64>) -> Stamps {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH - Duration::from_secs(2));
    clock.advance(Duration::from_millis(1500));
    Stamps::new(
        clock.clock(),
        untrusted(),
        BootId::new("boot-1").unwrap(),
        start,
    )
    .unwrap()
}

/// The body of the first one. Its fields are written in this order.
#[derive(Debug)]
struct Asked;

impl Body for Asked {
    const KIND: EntryKind = EntryKind::listed("base.example.refused");
}

impl serde::Serialize for Asked {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map([("asked", json!(21.5)), ("note", json!("Süd"))])
    }
}

fn refused() -> Entry {
    let (point, equipment, device): (PointId, EquipmentId, DeviceId) = (id(1), id(2), id(3));
    let entry = Entry::of(Act {
        stamp: stamps_before_1970(Some(7)).now(),
        source: None,
        operation: Some("points.command"),
        actor: Actor {
            who: Who::PersonAsNamed(Name::new("Zoë Müller 東京").unwrap()),
            session: None,
            origin: Some(Personal::new(Mark::new("site").unwrap())),
        },
        subject: Subject::of(point),
        others: vec![Subject::of(equipment), Subject::of(device)],
        outcome: Some(Outcome::Refused("out_of_range")),
        body: Asked,
    });
    entry.unwrap()
}

fn seen() -> Entry {
    let act = Act {
        stamp: stamps_before_1970(None).now(),
        source: Some(UNIX_EPOCH + Duration::from_micros(1_797_690_600_000_001)),
        ..act(&stamps().1, json!({}))
    };
    Entry::of(act).unwrap()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn an_entry_has_the_bytes_and_the_hash_that_the_note_gives_it() {
    let (first, second) = (refused(), seen());
    let bytes = bytes::of(&first.columns(1, &[0; 32], true), first.others());
    assert_eq!(hex(&bytes), REFUSED.concat());
    let hash = Digest::of(&bytes);
    assert_eq!(hash.to_string(), HASH_OF_REFUSED);

    let bytes = bytes::of(&second.columns(2, hash.as_bytes(), false), second.others());
    assert_eq!(hex(&bytes), SEEN.concat());
    assert_eq!(Digest::of(&bytes).to_string(), HASH_OF_SEEN);
}

/// Each value under the name that the note gives its column, and the hash of the one entry in the other.
#[test]
fn the_store_has_the_values_that_were_hashed_each_in_its_column() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let (first, second) = (refused(), seen());
    assert_eq!(writer.change(|change| append_late(change, &first)), Ok(1));
    assert_eq!(writer.change(|change| append(change, &second)), Ok(2));

    let row = |sequence: i64| -> Vec<String> {
        let reader = plain(&folder);
        let texts = "SELECT concat_ws('|', sequence, lower(hex(previous_hash)), at_utc_us, recorded_late, \
             clock_trusted, ifnull(start, '-'), boot, boot_ns, ifnull(source_utc_us, '-'), kind, \
             ifnull(operation, '-'), actor_kind, ifnull(actor, '-'), ifnull(actor_name, '-'), \
             ifnull(actor_sponsor, '-'), ifnull(actor_session, '-'), ifnull(actor_origin, '-'), \
             ifnull(actor_known, '-'), subject, subject_kind, ifnull(outcome, '-'), ifnull(reason, '-'), \
             body, lower(hex(hash))) FROM base_journal WHERE sequence = ?";
        let texts: String = reader
            .query_row(texts, [sequence], |row| row.get(0))
            .unwrap();
        texts.split('|').map(str::to_owned).collect()
    };
    let (point, equipment, device): (PointId, EquipmentId, DeviceId) = (id(1), id(2), id(3));
    let (point, device) = (point.to_string(), device.to_string());
    let (nothing, asked) = ("0".repeat(64), r#"{"asked":21.5,"note":"Süd"}"#);
    let expected = [
        ["1", &nothing, "-500000", "1", "0", "7"],
        [
            "boot-1",
            "1500000000",
            "-",
            "base.example.refused",
            "points.command",
            "person",
        ],
        ["-", "Zoë Müller 東京", "-", "-", "site", "given_by_caller"],
        [
            &point,
            "point",
            "refused",
            "out_of_range",
            asked,
            HASH_OF_REFUSED,
        ],
    ];
    assert_eq!(row(1), expected.concat());
    let expected = [
        ["2", HASH_OF_REFUSED, "-500000", "0", "0", "-"],
        [
            "boot-1",
            "1500000000",
            "1797690600000001",
            "base.example.seen",
            "-",
            "at_the_device",
        ],
        ["-", "-", "-", "-", "-", "-"],
        [&device, "field_device", "-", "-", "{}", HASH_OF_SEEN],
    ];
    assert_eq!(row(2), expected.concat());

    let reader = plain(&folder);
    let beside: Vec<_> = { others(&reader, 1).into_iter() }
        .map(|it| (it.id().to_owned(), it.kind().to_owned()))
        .collect();
    let expected = [
        (device, "field_device".to_owned()),
        (equipment.to_string(), "equipment".to_owned()),
    ];
    assert_eq!(beside, expected);
    assert_eq!(others(&reader, 2), []);
}

/// Every hash here is another one.
#[test]
fn whatever_is_changed_in_an_entry_changes_its_hash() {
    let entry = refused();
    let columns = entry.columns(1, &[0; 32], true);
    let hash = |columns: &_, others: &[Subject]| Digest::of(&bytes::of(columns, others));
    let mut hashes = vec![hash(&columns, entry.others())];
    for column in 0..COVERED {
        let mut others = vec![Value::Missing, "".into(), 0.into(), 9.into(), "0".into()];
        others.retain(|other| *other != columns[column]);
        for other in others {
            let mut changed = columns.clone();
            changed[column] = other;
            hashes.push(hash(&changed, entry.others()));
        }
    }

    let [device, equipment] = entry.others() else {
        panic!("{:?}", entry.others());
    };
    let point = Subject::of(id::<crate::id::kind::Point>(9));
    let as_text = |id: &str, kind: &str| Subject::as_stored(id.to_owned(), kind.to_owned());
    let of_another_kind = as_text(device.id(), "point");
    // The same letters, of which the last one belongs to the kind.
    let (id, last) = device.id().split_at(device.id().len() - 1);
    let shifted = as_text(id, &format!("{last}{}", device.kind()));
    let sides: [&[&Subject]; 7] = [
        &[],
        &[device],
        &[equipment],
        &[device, equipment, &point],
        &[device, &point],
        &[&of_another_kind, equipment],
        &[&shifted, equipment],
    ];
    for side in sides {
        let side: Vec<Subject> = side.iter().map(|it| (*it).clone()).collect();
        hashes.push(hash(&columns, &side));
    }
    let all = hashes.len();
    assert!(all > 100, "{all}");
    hashes.sort_unstable();
    hashes.dedup();
    assert_eq!(hashes.len(), all);
}

/// Two neighbours that would have the same bytes if their lengths were not in them: the byte that says that a value is
/// there can also be a letter of a text.
#[test]
fn a_letter_that_moves_into_the_next_value_changes_the_hash() {
    let pairs = [("a\u{1}b", "c"), ("a", "b\u{1}c")];
    let entry = refused();
    let [one, other] = pairs.map(|(kind, operation)| {
        let mut columns = entry.columns(1, &[0; 32], true);
        (columns[9], columns[10]) = (kind.into(), operation.into());
        Digest::of(&bytes::of(&columns, &[]))
    });
    assert_ne!(one, other);
    let columns = entry.columns(1, &[0; 32], true);
    let [one, other] = pairs.map(|(id, kind)| {
        let beside = Subject::as_stored(id.to_owned(), kind.to_owned());
        Digest::of(&bytes::of(&columns, &[beside]))
    });
    assert_ne!(one, other);
}
