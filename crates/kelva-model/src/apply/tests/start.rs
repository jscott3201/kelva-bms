//! What each subsystem runs after a start.

use super::log::Log;
use super::*;

/// Every subsystem has said something about the revision that the node was stopped after, or none of them.
#[test]
fn what_was_published_and_not_applied_before_the_stop_is_applied_by_the_next_start() {
    let mut site = site_with(1);
    let before = node(&site, vec![part(&site, "points"), part(&site, "drivers")]);
    before.publishes_past_them(&mut site);
    drop(before);
    let stopped = |name| row(&site.folder.file(), name);
    assert_eq!([stopped("points"), stopped("drivers")], [runs(1), runs(1)]);

    let after = node(&site, vec![part(&site, "points"), part(&site, "drivers")]);
    let stored = |name| row(&site.folder.file(), name);
    assert_eq!([stored("points"), stored("drivers")], [runs(2), runs(2)]);
    assert_eq!([after.part(0).given(), after.part(1).given()], [[2], [2]]);
}

/// The gap is there again after each start, for as long as nobody has put the cause right.
#[test]
fn one_that_cannot_take_the_head_goes_back_to_the_revision_that_it_ran() {
    let mut site = site_with(1);
    let refuses = |site: &Site| {
        let hand = part(site, "drivers");
        hand.does(2, Does::Refuses);
        hand.does(3, Does::Refuses);
        vec![part(site, "points"), hand]
    };
    let first = node(&site, refuses(&site));
    assert!(first.publishes(&mut site).is_ok());
    first.settles(&site);
    assert!(first.publishes(&mut site).is_ok());
    first.settles(&site);
    drop(first);
    for _ in 0..2 {
        let next = node(&site, refuses(&site));
        assert_eq!(
            [next.part(0).runs(), next.part(1).runs()],
            [Some(3), Some(1)]
        );
        assert_eq!([next.gap(0), next.gap(1)], [None, Some((3, "refused"))]);
        assert_eq!(next.part(1).given(), [3, 1]);
    }
    let last = node(&site, vec![part(&site, "points"), part(&site, "drivers")]);
    assert_eq!((last.part(1).runs(), last.gap(1)), (Some(3), None));
}

/// An older revision could give back what somebody has taken away.
#[test]
fn one_that_may_not_go_back_stays_without_a_revision_until_it_takes_a_newer_one() {
    let mut site = site_with(1);
    let decides = |site: &Site| {
        let hand = with(site, "access", |it| it.may_go_back = false, |_| {});
        hand.does(2, Does::Refuses);
        vec![hand]
    };
    let before = node(&site, decides(&site));
    assert!(before.publishes(&mut site).is_ok());
    before.settles(&site);
    // While it runs it stays on the one before.
    assert_eq!(before.part(0).runs(), Some(1));
    drop(before);
    for _ in 0..2 {
        let after = node(&site, decides(&site));
        assert_eq!(
            (after.part(0).runs(), after.gap(0)),
            (None, Some((2, "refused")))
        );
        assert_eq!(after.part(0).given(), [2]);
        let row = row(&site.folder.file(), "access").unwrap();
        assert_eq!((row.revision, row.goes_back_to), (None, None));
    }
    let after = node(&site, decides(&site));
    assert!(after.publishes(&mut site).is_ok());
    after.settles(&site);
    assert_eq!((after.part(0).runs(), after.gap(0)), (Some(3), None));
}

/// A cause that has to do with neither of the two revisions, such as a port that is in use.
#[test]
fn one_that_can_take_neither_runs_none_and_the_next_start_still_knows_where_to_go_back_to() {
    let mut site = site_with(1);
    drop(node(&site, vec![part(&site, "drivers")]));
    let refuses = |revisions: &[u64]| {
        let hand = part(&site, "drivers");
        revisions
            .iter()
            .for_each(|it| hand.does(*it, Does::Refuses));
        vec![hand]
    };
    let [neither, only_the_head] = [refuses(&[2, 1]), refuses(&[2])];
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    let after = node(&site, neither);
    assert_eq!(
        (after.part(0).runs(), after.gap(0)),
        (None, Some((2, "refused")))
    );
    assert_eq!(after.part(0).given(), [2, 1]);
    let expected = Row {
        revision: None,
        goes_back_to: Some(1),
        gap: Some((2, "refused".to_owned())),
    };
    assert_eq!(row(&site.folder.file(), "drivers"), Some(expected));
    drop(after);
    let next = node(&site, only_the_head);
    assert_eq!(next.part(0).runs(), Some(1));
}

/// The first start and every later one, and nobody goes back. The start that comes after a repair is as any other.
#[test]
fn while_the_settings_file_has_made_the_head_a_start_is_refused_when_a_subsystem_cannot_take_it() {
    let mut site = site_with(1);
    let hands = |site: &Site, drivers| vec![part(site, "points"), drivers];
    for (head, before) in [(1, None), (2, Some(1))] {
        for _ in 0..2 {
            let hand = part(&site, "drivers");
            hand.does(head, Does::Refuses);
            let drivers = Arc::clone(&hand.part);
            let refused = try_start(&site, hands(&site, hand), HeadBy::TheSettingsFile);
            let refused = refused.err().unwrap();
            let says = "the node cannot run what its settings file says:";
            assert_eq!(
                refused.to_string(),
                format!("{says}\n  drivers: no \\u{{202e}}room")
            );
            assert_eq!(refused.for_the_log(), format!("{says} drivers=refused"));
            assert_eq!((drivers.runs(), drivers.given()), (None, vec![head]));
            let row = row(&site.folder.file(), "drivers").unwrap();
            assert_eq!((row.revision, row.goes_back_to), (None, before));
        }
        let silent = hangs_at_a_start(&site, "drivers", head);
        let refused = try_start(&site, vec![silent], HeadBy::TheSettingsFile).err();
        assert!(
            matches!(refused, Some(NotStarted::NotTaken(_))),
            "{refused:?}"
        );
        let repaired = hands(&site, part(&site, "drivers"));
        let started = try_start(&site, repaired, HeadBy::TheSettingsFile).unwrap();
        started.settles(&site);
        assert_eq!(started.part(1).runs(), Some(head));
        drop(started);
        let next = documents(&fan(&format!("Blower {head}")));
        publish_on(&mut site.writer, Some(head), &next).unwrap();
    }
}

/// Its time ends in the middle of a step, which says that another one has taken the head.
#[test]
fn a_start_from_the_settings_file_never_goes_on_without_one_that_has_said_nothing() {
    let site = site_with(1);
    let clock = site.clock.clone();
    let (_log, _guard) = Log::new(move |line| {
        if line.contains("runs a site revision") {
            clock.advance(LONGEST_SILENCE);
        }
    });
    let drivers = part(&site, "drivers");
    drivers.does(1, Does::Hangs);
    let hands = vec![part(&site, "points"), drivers];
    let refused = try_start(&site, hands, HeadBy::TheSettingsFile)
        .err()
        .unwrap();
    assert!(
        refused.for_the_log().ends_with(": drivers=no_answer"),
        "{refused:?}"
    );
}

/// One refuses the head in its last second and hangs with the one from before. The other says no to the head when nobody
/// waits for it any more, and hangs as well.
#[test]
fn a_start_ends_after_two_times_60_s_whatever_the_subsystems_say_and_when() {
    let mut site = site_with(1);
    drop(node(
        &site,
        vec![part(&site, "points"), part(&site, "drivers")],
    ));
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    let begins = site.clock.clock().now().monotonic();
    let advances = |seconds| {
        let clock = site.clock.clone();
        move || clock.advance(Duration::from_secs(seconds))
    };
    let (last, rest) = (advances(59), advances(2));
    let points = with(
        &site,
        "points",
        |_| {},
        move |given| {
            if given == 1 {
                rest()
            }
        },
    );
    let says = points.lets_go.clone();
    let late = move |given| {
        last();
        if given == 1 {
            says.send(Err("no".to_owned())).unwrap();
        }
    };
    let hands = vec![points, with(&site, "drivers", |_| {}, late)];
    for (at, revision) in [(0, 2), (0, 1), (1, 1)] {
        hands[at].does(revision, Does::Hangs);
    }
    hands[1].does(2, Does::Refuses);
    let node = try_start(&site, hands, HeadBy::ADraft).unwrap();
    let spent = site
        .clock
        .clock()
        .now()
        .monotonic()
        .checked_duration_since(begins);
    assert_eq!(spent, Some(LONGEST_SILENCE * 2));
    assert_eq!([node.gap(0), node.gap(1)], [Some((2, "refused")); 2]);
    assert_eq!(
        [node.part(0).given(), node.part(1).given()],
        [[2, 1], [2, 1]]
    );
}

/// The start goes on without it after its time, and it goes back when it says no after that.
#[test]
fn one_that_hangs_at_a_start_has_a_gap_and_what_it_says_later_counts() {
    for (says, given, runs) in [(Ok(()), vec![2], 2), (Err("no"), vec![2, 1], 1)] {
        let mut site = site_with(1);
        drop(node(
            &site,
            vec![part(&site, "points"), part(&site, "drivers")],
        ));
        publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
        let hands = vec![part(&site, "points"), hangs_at_a_start(&site, "drivers", 2)];
        let after = node(&site, hands);
        assert_eq!(
            [after.part(0).runs(), after.part(1).runs()],
            [Some(2), None]
        );
        assert_eq!(after.gap(1), Some((2, "no_answer")));
        after.hands[1].says(says);
        after.settles(&site);
        assert_eq!(
            (after.part(1).given(), after.part(1).runs()),
            (given, Some(runs))
        );
    }
}

/// Nobody hides the first gap, and the start does not wait for it without an end.
#[test]
fn one_that_hangs_while_it_goes_back_runs_none_until_it_has_answered() {
    let mut site = site_with(1);
    drop(node(&site, vec![part(&site, "drivers")]));
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    let hand = hangs_at_a_start(&site, "drivers", 1);
    hand.does(2, Does::Refuses);
    let after = node(&site, vec![hand]);
    assert_eq!(
        (after.part(0).runs(), after.gap(0)),
        (None, Some((2, "refused")))
    );
    after.hands[0].says(Ok(()));
    after.settles(&site);
    assert_eq!(
        (after.part(0).runs(), after.gap(0)),
        (Some(1), Some((2, "refused")))
    );
}

#[test]
fn a_site_without_a_revision_starts_and_its_first_one_is_given_to_everybody() {
    let mut site = Site::empty();
    let node = node(&site, vec![part(&site, "points")]);
    assert_eq!((node.part(0).runs(), node.gap(0)), (None, None));
    assert!(node.publishes(&mut site).is_ok());
    node.settles(&site);
    assert_eq!(node.part(0).runs(), Some(1));
}

#[test]
fn a_subsystem_that_is_no_more_loses_its_row_and_a_new_one_gets_one() {
    let site = site_with(1);
    drop(node(
        &site,
        vec![part(&site, "points"), part(&site, "drivers")],
    ));
    drop(node(
        &site,
        vec![part(&site, "points"), part(&site, "alarms")],
    ));
    let rows = ["points", "drivers", "alarms"].map(|name| row(&site.folder.file(), name));
    assert_eq!(rows, [runs(1), None, runs(1)]);
}

/// Somebody has altered the table: a row is no one's, and another names a revision that there never was.
#[test]
fn a_row_that_the_node_has_not_written_refuses_no_start_and_brings_no_revision() {
    let site = site_with(1);
    drop(node(&site, vec![part(&site, "points")]));
    let sql = "\
INSERT INTO model_applied (subsystem, since_utc_us) VALUES (CAST(x'ff' AS TEXT), 0);
UPDATE model_applied SET revision = 7 WHERE subsystem = 'points'";
    by_hand(&site.folder, sql);
    let hand = part(&site, "points");
    hand.does(1, Does::Refuses);
    let node = node(&site, vec![hand]);
    assert_eq!(
        (node.part(0).given(), node.gap(0)),
        (vec![1], Some((1, "refused")))
    );
}

/// An older revision may allow what the head no longer does.
#[test]
fn a_head_that_cannot_be_read_refuses_the_start_and_an_older_one_only_leaves_its_subsystem_without()
{
    let mut site = site_with(1);
    drop(node(&site, vec![part(&site, "drivers")]));
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    let alters = |name: &str| {
        let sql = "UPDATE model_section_document SET document = '{ }' WHERE document LIKE";
        by_hand(&site.folder, &format!("{sql} '%{name}%'"));
    };
    let refuses = || {
        let hand = part(&site, "drivers");
        hand.does(2, Does::Refuses);
        vec![hand]
    };
    alters("Fan 0");
    let after = node(&site, refuses());
    assert_eq!(
        (after.part(0).runs(), after.gap(0)),
        (None, Some((2, "refused")))
    );
    assert_eq!(after.part(0).given(), [2]);
    drop(after);
    alters("Blower");
    let refused = try_start(&site, refuses(), HeadBy::ADraft).err();
    let altered = Unreadable::Altered {
        revision: 2,
        part: revision::Part::Section(crate::section::Section::Drivers),
    };
    assert_eq!(refused, Some(NotStarted::Unreadable(altered)));
    // This can pass, and the same start is tried again.
    let busy = NotStarted::from(Unreadable::Store(StoreError::Busy));
    assert_eq!(busy, NotStarted::Store(StoreError::Busy));
}
