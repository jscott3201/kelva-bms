//! What the node itself cannot read, look up or give to a subsystem.

use super::*;

/// The node gives it as soon as it can, because nobody has said no to it yet.
#[test]
fn what_could_not_be_given_is_tried_again_and_is_a_gap_after_60_s() {
    let no_thread: fn(&Node, &Site, bool) = |node, _, is_broken| {
        lock(&node.applier.work).start_one = if is_broken { |_, _| false } else { start };
    };
    let no_table: fn(&Node, &Site, bool) = |_, site, is_broken| {
        let table = "model_section_document";
        let (from, to) = if is_broken {
            (table, "elsewhere")
        } else {
            ("elsewhere", table)
        };
        names(site, from, to);
    };
    for breaks in [no_thread, no_table] {
        let mut site = site_with(1);
        let node = node(&site, vec![part(&site, "points")]);
        node.publishes_past_them(&mut site);
        breaks(&node, &site, true);
        for _ in 0..5 {
            assert_eq!(node.applier.step(), Some(TRY_AGAIN));
            assert_eq!(node.gap(0), None);
            site.clock.advance(TRY_AGAIN);
        }
        node.applier.step();
        site.clock.advance(TRY_AGAIN);
        node.applier.step();
        assert_eq!(node.gap(0), Some((2, "not_offered")));
        breaks(&node, &site, false);
        node.applier.step();
        assert_eq!(node.part(0).given(), [1]);
        site.clock.advance(TRY_AGAIN);
        // It has it now, and all of the time for it.
        node.hands[0].does(2, Does::Hangs);
        node.settles(&site);
        assert_eq!(node.applier.step(), Some(LONGEST_SILENCE));
        assert_eq!(node.gap(0), Some((2, "not_offered")));
        site.clock.advance(LONGEST_SILENCE);
        node.applier.step();
        assert_eq!(node.gap(0), Some((2, "no_answer")));
        node.hears(0, Ok(()), &site);
        assert_eq!(node.state(0), (Some(2), None));
    }
}

#[test]
fn nobody_waits_for_the_next_try_of_the_node_after_a_publish_or_when_they_ask() {
    let publishes: fn(&Node, &mut Site) = |node, site| {
        node.publishes_past_them(site);
    };
    let asks: fn(&Node, &mut Site) = |node, _| node.applier.offer_again();
    for (does, runs) in [(publishes, 3), (asks, 2)] {
        let mut site = site_with(1);
        let node = node(&site, vec![part(&site, "points")]);
        node.publishes_past_them(&mut site);
        let starts = |it: Starts| lock(&node.applier.work).start_one = it;
        starts(|_, _| false);
        assert_eq!(node.applier.step(), Some(TRY_AGAIN));
        starts(start);
        assert_eq!(node.applier.step(), Some(TRY_AGAIN));
        does(&node, &mut site);
        node.settles(&site);
        assert_eq!(node.part(0).runs(), Some(runs));
    }
}

/// Somebody plans meanwhile, and the subsystem still thinks about that when the 10 s end.
#[test]
fn one_that_prepares_when_the_node_tries_again_is_looked_at_every_second_until_it_is_free() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    node.publishes_past_them(&mut site);
    lock(&node.applier.work).start_one = |_, _| false;
    assert_eq!(node.applier.step(), Some(TRY_AGAIN));
    lock(&node.applier.work).start_one = start;
    let asked = &node.publisher.subsystems.as_ref().unwrap()[0];
    let still = asked.begins(publish::Work::Prepares);
    for time in [TRY_AGAIN, Duration::ZERO, PREPARES] {
        site.clock.advance(time);
        assert_eq!(node.applier.step(), Some(PREPARES));
    }
    drop(still);
    node.settles(&site);
    assert_eq!(node.state(0), (Some(2), None));
}

/// The store cannot read the one that the first goes back to. The others go back to theirs.
#[test]
fn a_revision_that_cannot_be_read_keeps_back_only_those_who_are_to_take_it() {
    let mut site = site_with(1);
    let first = node(&site, two(&site));
    first.hands[0].does(2, Does::Refuses);
    first.takes(&mut site);
    drop(first);
    publish_on(&mut site.writer, Some(2), &documents(&fan("Blower"))).unwrap();
    // Neither takes anything at first, and each knows where to go back to.
    let hands = ["points", "drivers"].map(|name| {
        let hand = part(&site, name);
        (1..4).for_each(|it| hand.does(it, Does::Refuses));
        hand
    });
    let node = node(&site, hands.into());
    cannot_read_the_first(&site);
    for (hand, before) in node.hands.iter().zip([1, 2]) {
        hand.does(3, Does::Hangs);
        hand.takes(before);
    }
    node.offers_again(&site);
    node.hears(0, Err("no"), &site);
    assert_eq!(node.applier.step(), Some(TRY_AGAIN));
    node.hears(1, Err("no"), &site);
    assert_eq!(node.run(), [None, Some(2)]);
}

/// That does not pass by itself, so nothing waits for it.
#[test]
fn a_revision_that_somebody_has_altered_is_given_to_nobody() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    node.publishes_past_them(&mut site);
    let alters = "UPDATE model_section_document SET document = '{ }'";
    by_hand(&site.folder, alters);
    assert_eq!(node.applier.step(), None);
    node.settles(&site);
    assert_eq!(node.state(0), (Some(1), Some((2, "not_offered"))));
    assert_eq!(node.part(0).given(), [1]);
}

/// The commit has failed and nobody knows how far it came, or its answer is lost.
#[test]
fn a_publish_of_which_nobody_knows_is_applied_when_it_is_stored() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    let unsure = |site: &mut Site| {
        let [fails, goes] = nobody_knows("model_revision");
        by_hand(&site.folder, &fails);
        let refused = node.publishes(site);
        assert!(matches!(refused, Err(Refused::NotKnown(_))), "{refused:?}");
        by_hand(&site.folder, &goes);
    };
    unsure(&mut site);
    assert_eq!(node.applier.step(), None);
    assert_eq!(node.part(0).given(), [1]);

    unsure(&mut site);
    // It was stored, and cannot be looked up at first.
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    names(&site, "model_revision", "elsewhere");
    assert_eq!(node.applier.step(), Some(TRY_AGAIN));
    names(&site, "elsewhere", "model_revision");
    // Nobody waits for that time who asks.
    node.offers_again(&site);
    assert_eq!(node.state(0), (Some(2), None));
}

/// The files are gone when the commit ends. What the applier has open still has the head that nobody opens again.
#[test]
fn a_publish_into_files_that_are_gone_is_applied_to_nobody_until_they_are_back() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    let file = site.folder.file().display().to_string();
    let moves = |from: &str, to: &str| {
        for end in ["", "-wal", "-shm"] {
            std::fs::rename(format!("{file}{from}{end}"), format!("{file}{to}{end}")).unwrap();
        }
    };
    moves("", ".away");
    node.applier.told.published(None, now(&site));
    assert_eq!(node.applier.step(), Some(TRY_AGAIN));
    assert_eq!(node.part(0).given(), [1]);
    moves(".away", "");
    site.clock.advance(TRY_AGAIN);
    node.settles(&site);
    assert_eq!(node.part(0).runs(), Some(2));
}
