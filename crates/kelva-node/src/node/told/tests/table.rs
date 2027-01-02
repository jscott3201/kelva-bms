//! The table, and the reading that takes nothing in it for granted.

use kelva_base::id::{EntityId, PointId};

use super::super::rows::{Row, Unreadable, puts};
use super::*;

/// The change of a row alone. That the entry goes with it is the work of whoever tells.
fn put<S: State>(kept: &mut Kept, subject: S::Of, before: Option<Row<S>>, after: S) -> Done {
    let change = Prepared::of(Some(puts(subject, before, after)), Vec::new()).unwrap();
    kept.writer.change(&change).unwrap()
}

/// No entry is appended here, so each row has the number 1.
fn row<S>(state: S) -> Option<Row<S>> {
    Some(Row { state, entry: 1 })
}

fn read(kept: &mut Kept) -> Rows {
    Keeps::rows(&mut kept.writer).unwrap()
}

/// The table has a list of the words of its own.
#[test]
fn each_state_but_the_best_goes_into_the_table_and_comes_back_and_its_end_takes_the_row_away() {
    let mut kept = Kept::new();
    let (network, device) = (network_id(), device_id(3));
    let stored = Done::Stored(None);
    for pair in NetworkTold::ALL.windows(2) {
        let before = (pair[0] > NetworkTold::Up).then(|| row(pair[0])).flatten();
        assert_eq!(put(&mut kept, network, before, pair[1]), stored);
        assert_eq!(
            read(&mut kept).networks.get(&network).copied(),
            row(pair[1])
        );
    }
    for pair in DeviceTold::ALL.windows(2) {
        let before = (pair[0] > DeviceTold::Online)
            .then(|| row(pair[0]))
            .flatten();
        assert_eq!(put(&mut kept, device, before, pair[1]), stored);
        assert_eq!(read(&mut kept).devices.get(&device).copied(), row(pair[1]));
    }
    let rows = read(&mut kept);
    assert_eq!((rows.networks.len(), rows.devices.len()), (1, 1));
    assert_eq!(
        put(&mut kept, network, row(NetworkTold::Down), NetworkTold::Up),
        stored
    );
    assert_eq!(
        put(
            &mut kept,
            device,
            row(DeviceTold::Replaced),
            DeviceTold::Online
        ),
        stored
    );
    assert_eq!(kept.rows(), []);
}

#[test]
fn a_change_of_a_row_that_is_another_one_than_it_was_left_does_nothing() {
    use DeviceTold::{Offline, Online, Replaced, Slow};
    let mut kept = Kept::new();
    let device = device_id(3);
    // There is none to change or to take away.
    for after in [Replaced, Online] {
        assert_eq!(
            put(&mut kept, device, row(Offline), after),
            Done::AlreadyThere
        );
    }
    assert_eq!(put(&mut kept, device, None, Offline), Done::Stored(None));
    let there = kept.rows();
    assert_eq!(there, [(device.to_string(), "offline".to_owned(), 1)]);
    let of_another_entry = Some(Row {
        state: Offline,
        entry: 2,
    });
    for before in [None, row(Slow), of_another_entry] {
        assert_eq!(put(&mut kept, device, before, Replaced), Done::AlreadyThere);
    }
    for before in [row(Slow), of_another_entry] {
        assert_eq!(put(&mut kept, device, before, Online), Done::AlreadyThere);
    }
    // And not that of another device.
    assert_eq!(
        put(&mut kept, device_id(4), row(Offline), Online),
        Done::AlreadyThere
    );
    assert_eq!(kept.rows(), there);
}

#[test]
fn the_table_takes_no_row_that_the_node_never_writes() {
    let kept = Kept::new();
    let other = Connection::open(kept.folder.store()).unwrap();
    let device = device_id(3);
    for (row, what) in [
        (
            format!("'{device}x', 'offline', 1"),
            "octet_length(subject)",
        ),
        (format!("'{device}', 'online', 1"), "state IN"),
        (format!("'{device}', 'up', 1"), "state IN"),
        (format!("'{device}', 'lost', 1"), "state IN"),
        (format!("'{device}', 'offline', 0"), "entry > 0"),
    ] {
        let written = other.execute(&format!("INSERT INTO node_told_health VALUES ({row})"), []);
        let error = written.unwrap_err().to_string();
        assert!(error.contains(what), "{row}: {error}");
    }
    let once = format!("INSERT INTO node_told_health VALUES ('{device}', 'offline', 1)");
    other.execute(&once, []).unwrap();
    assert!(other.execute(&once, []).is_err());
}

/// One with a wrong number can be read, and so can those beside it.
#[test]
fn a_row_that_says_nothing_comes_back_as_what_stands_there_with_a_bound_and_cleaned() {
    let mut kept = Kept::new();
    let (network, device) = (network_id(), device_id(3));
    let point = PointId::mint(UNIX_EPOCH, [1; 10]).unwrap();
    let too_long = "(longer than any that the node writes)";
    let [network_text, device_text, point] =
        [network.into(), device.into(), EntityId::from(point)].map(|id| id.to_string());
    let cases = [
        (
            "replace(hex(zeroblob(500000)), '00', 'x')",
            "'offline'",
            too_long,
            "offline",
        ),
        (
            &format!("'{device_text}x'"),
            "'offline'",
            too_long,
            "offline",
        ),
        ("CAST(x'ff41' AS TEXT)", "'offline'", "\u{fffd}A", "offline"),
        (
            "'a' || char(10) || 'b'",
            "'offline'",
            "a\u{fffd}b",
            "offline",
        ),
        ("''", "'offline'", "", "offline"),
        (
            &format!("upper('{device_text}')"),
            "'offline'",
            &device_text.to_uppercase(),
            "offline",
        ),
        (&format!("'{point}'"), "'offline'", &point, "offline"),
        // A word of the other kind, the best one, two that are none, and none at all.
        (&format!("'{device_text}'"), "'down'", &device_text, "down"),
        (
            &format!("'{network_text}'"),
            "'offline'",
            &network_text,
            "offline",
        ),
        (
            &format!("'{device_text}'"),
            "'online'",
            &device_text,
            "online",
        ),
        (
            &format!("'{device_text}'"),
            "'Offline'",
            &device_text,
            "Offline",
        ),
        (
            &format!("'{device_text}'"),
            "'lost' || char(10)",
            &device_text,
            "lost\u{fffd}",
        ),
        (
            &format!("'{device_text}'"),
            "CAST(x'ff' AS TEXT)",
            &device_text,
            "\u{fffd}",
        ),
        (
            &format!("'{device_text}'"),
            "hex(zeroblob(500000))",
            &device_text,
            too_long,
        ),
    ];
    for (subject, state, subject_seen, state_seen) in cases {
        kept.by_hand(&format!(
            "DELETE FROM node_told_health;
            INSERT INTO node_told_health VALUES ('{}', 'slow', -7), ({subject}, {state}, 1);",
            device_id(9)
        ));
        let rows = read(&mut kept);
        let [Unreadable { subject, state, .. }] = &rows.unreadable[..] else {
            panic!("{subject} {state}: {rows:?}");
        };
        assert_eq!((&**subject, &**state), (subject_seen, state_seen));
        assert!(rows.networks.is_empty(), "{rows:?}");
        let other = Row {
            state: DeviceTold::Slow,
            entry: -7,
        };
        assert_eq!(rows.devices, [(device_id(9), other)].into());
        // It goes by its row id, and no other one goes with it.
        let goes = rows.unreadable[0].goes().unwrap();
        assert_eq!(kept.writer.change(&goes), Ok(Done::Stored(None)));
        assert_eq!(kept.writer.change(&goes), Ok(Done::AlreadyThere));
        assert_eq!(kept.rows().len(), 1);
    }
}

/// The rows that a connection still reads may be in files that no start opens any more.
#[test]
fn a_reading_does_not_count_when_the_files_are_no_longer_where_they_were() {
    let mut kept = Kept::new();
    assert!(Keeps::rows(&mut kept.writer).is_ok());
    let (from, to) = (kept.folder.store(), kept.folder.0.join("away"));
    std::fs::rename(&from, &to).unwrap();
    assert_eq!(Keeps::rows(&mut kept.writer).unwrap_err(), StoreError::Gone);
    std::fs::rename(&to, &from).unwrap();
    assert!(Keeps::rows(&mut kept.writer).is_ok());
}
