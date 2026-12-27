//! What a process goes on from that is started again in the same boot: after a kill, after a stop, and when the journal
//! cannot be read.

use kelva_base::journal::{Body, EntryKind};
use serde::Serialize;

use super::*;
use crate::node::tests::building::untrusted;

const DAY: Duration = Duration::from_secs(24 * 3600);

impl Process {
    /// The node is stopped in order this long after its last look. The store takes what it gets then, if it takes anything.
    fn stop_after(&mut self, time: Duration) {
        self.clock.advance(time);
        self.watch.look_at_the_end(&mut self.entries);
        while self.by_hand.store_next().is_some() {}
    }
}

/// The entry has a later time than the look, and what happened in between is not lost.
#[test]
fn a_clock_that_is_set_between_a_look_and_its_entry_is_not_trusted_after_a_restart() {
    let site = Site::new();
    site.chip_is_ahead(0);
    let mut node = site.begin("first");
    node.is_set_by(60);
    node.watch.look(&mut node.entries);
    let of_the_first_look = node.by_hand.store_next();
    assert!(of_the_first_look.is_some_and(|(.., is_stored)| is_stored));
    drop(node);
    assert_eq!(site.start("first").reason(), TrustReason::Stepped);

    let site = Site::new();
    site.system.says(true);
    let mut node = site.start("first");
    node.is_set_by(5);
    let clock = site.clock.clone();
    // The second reading of a look is the one that counts.
    site.clock.after_reading(2, move || set_by(&clock, 60));
    node.look_after(SECOND);
    assert_eq!(site.bodies(STEPPED).len(), 1);
    drop(node);
    site.system.says(false);
    assert_eq!(site.start("first").reason(), TrustReason::Stepped);
}

/// Neither has an entry of the trust. That of the step is the only one after the first look, and has the clocks to go on from.
#[test]
fn a_step_takes_the_trust_from_the_next_process_only_when_it_took_it_from_this_one() {
    for (is_synchronised, expected) in [(true, TrustReason::Kept), (false, TrustReason::Stepped)] {
        let site = Site::new();
        site.system.says(true);
        let mut node = site.start("first");
        site.system.says(is_synchronised);
        node.is_set_by(60);
        node.look_after(SECOND);
        drop(node);
        site.system.says(false);
        assert_eq!(site.start("first").reason(), expected);
        assert_eq!(
            (site.bodies(STEPPED).len(), site.reasons()[0][1].clone()),
            (1, json!("synchronised"))
        );
    }
}

/// A change waits for its minute, and is stored after a step that came later. Another step waits as well, and is stored when
/// nobody can say how the clock stands. The change of the same look has it.
#[test]
fn the_order_of_a_change_and_a_step_is_that_of_their_looks() {
    let site = Site::new();
    let mut node = site.start("first");
    site.system.says(true);
    node.look_after(10 * SECOND);
    node.is_set_by(5);
    node.look_after(10 * SECOND);
    node.look_after(40 * SECOND);
    let newest = "SELECT kind FROM base_journal ORDER BY sequence DESC LIMIT 1";
    let newest: String = site
        .store()
        .query_row(newest, [], |row| row.get(0))
        .unwrap();
    assert_eq!(newest, CHANGED);
    drop(node);
    site.system.says(false);
    assert_eq!(site.start("first").reason(), TrustReason::Kept);
    assert_eq!(site.bodies(STEPPED).len(), 1);

    let site = Site::new();
    let mut node = site.start("first");
    node.is_set_by(5);
    node.look_after(5 * SECOND);
    node.is_set_by(5);
    site.system.says(true);
    node.look_after(5 * SECOND);
    node.look_after(50 * SECOND);
    site.system.cannot_say();
    node.look_after(5 * SECOND);
    assert_eq!(
        (site.bodies(CHANGED).len(), site.bodies(STEPPED).len()),
        (2, 2)
    );
    drop(node);
    site.system.says(false);
    assert_eq!(site.start("first").reason(), TrustReason::Kept);
}

/// The boot clock begins again with each boot, so the step was found later by it than anything in the next one.
#[test]
fn a_step_of_an_earlier_boot_is_none_of_this_one() {
    let mut site = Site::new();
    site.system.says(true);
    let mut node = site.start("first");
    node.is_set_by(5);
    node.look_after(HOUR);
    drop(node);
    assert_eq!(site.bodies(STEPPED).len(), 1);
    site.clock = SimulatedClock::starting_at(noon() + 2 * HOUR);
    site.start("second").look_after(2 * HOUR);
    site.system.says(false);
    assert_eq!(site.start("second").reason(), TrustReason::Kept);
}

/// The server is away and both are started again, ten days after the last change.
#[test]
fn a_clock_that_was_synchronised_until_the_stop_is_kept_for_seven_days_from_there() {
    let site = Site::new();
    site.system.says(true);
    let mut node = site.start("first");
    node.look_after(10 * DAY);
    node.stop_after(SECOND);
    let bodies = site.bodies(CHANGED);
    let [_, last] = &bodies[..] else {
        panic!("{bodies:?}")
    };
    assert_eq!(last["before"], last["after"]);
    assert_eq!(last["held_back"], 0);
    assert_eq!(last["last_synchronisation"], last["found_at"]);
    drop(node);
    site.system.says(false);
    let mut node = site.start("first");
    assert_eq!(node.reason(), TrustReason::Kept);
    node.look_after(7 * DAY);
    assert_eq!(node.reason(), TrustReason::Kept);
    node.look_after(SECOND);
    assert_eq!(node.reason(), TrustReason::TooLongAgo);
}

#[test]
fn a_clock_that_is_set_after_the_last_look_of_a_stop_is_not_trusted_by_the_next_process() {
    let site = Site::new();
    site.system.says(true);
    site.start("first").stop_after(HOUR);
    site.system.says(false);
    set_by(&site.clock, 60);
    assert_eq!(site.start("first").reason(), TrustReason::Stepped);
}

/// Nobody knows then that the clock was synchronised for ten days. Nothing has changed, and nobody says that it has.
#[test]
fn after_a_kill_or_when_the_store_refuses_the_last_entry_the_change_before_it_counts() {
    for is_killed in [true, false] {
        let site = Site::new();
        site.system.says(true);
        let mut node = site.start("first");
        node.look_after(10 * DAY);
        if !is_killed {
            let log = Log::new();
            site.move_store(true);
            node.stop_after(SECOND);
            site.move_store(false);
            node.watch.tell_of_the_untold();
            assert_eq!(log.with("the last changes of the trust").len(), 0);
        }
        drop(node);
        site.system.says(false);
        assert_eq!(site.start("first").reason(), TrustReason::TooLongAgo);
    }
}

/// The disk is full from the moment on at which the server is gone, and at the stop it is free again, or it is not.
#[test]
fn a_clock_whose_loss_of_the_server_was_never_stored_is_kept_for_seven_days_and_not_for_fourteen() {
    for is_free in [true, false] {
        let site = Site::new();
        site.system.says(true);
        let mut node = site.start("first");
        node.look_after(10 * DAY);
        site.system.says(false);
        site.move_store(true);
        let log = Log::new();
        for _ in 0..6 {
            node.look_after(DAY);
        }
        node.look_after(23 * HOUR);
        assert_eq!(node.reason(), TrustReason::Kept);
        let misses = "the journal misses an entry of the clock";
        assert_eq!(log.with(misses).len(), 1, "seven tries, and one line");
        if is_free {
            site.move_store(false);
        }
        node.stop_after(SECOND);
        if !is_free {
            site.move_store(false);
        }
        drop(node);
        let mut node = site.start("first");
        if is_free {
            assert_eq!(node.reason(), TrustReason::Kept);
            node.look_after(HOUR - SECOND);
            assert_eq!(node.reason(), TrustReason::Kept);
            node.look_after(SECOND);
        }
        assert_eq!(node.reason(), TrustReason::TooLongAgo);
    }
}

#[test]
fn a_change_that_waits_for_its_minute_has_its_entry_at_the_stop_and_there_is_one_at_most() {
    let site = Site::new();
    site.system.says(true);
    let mut node = site.start("first");
    node.look_after(30 * SECOND);
    site.system.says(false);
    node.look_after(10 * SECOND);
    assert_eq!(site.bodies(CHANGED).len(), 1);
    node.stop_after(10 * SECOND);
    let kept = site.bodies(CHANGED).pop().unwrap();
    assert_eq!(
        (&kept["after"]["reason"], &kept["held_back"]),
        (&json!("kept"), &json!(1))
    );
    let boot = |of: &str| kept[of]["boot_ns"].as_u64();
    assert_eq!(boot("last_synchronisation"), Some(30_000_000_000));
    assert_eq!(boot("found_at"), Some(50_000_000_000));
    drop(node);
    let mut node = site.start("first");
    node.look_after(7 * DAY - 20 * SECOND);
    assert_eq!(node.reason(), TrustReason::Kept);
    node.look_after(SECOND);
    assert_eq!(node.reason(), TrustReason::TooLongAgo);
    // The journal has that already, and the clock is not synchronised.
    let entries = site.bodies(CHANGED).len();
    node.stop_after(MINUTE);
    assert_eq!(site.bodies(CHANGED).len(), entries);
    // The last look itself finds a change, and that is no reason for two.
    site.system.says(true);
    let mut node = site.start("first");
    site.system.says(false);
    node.stop_after(SECOND);
    assert_eq!(
        site.reasons()[entries..],
        [
            [json!("too_long_ago"), json!("synchronised")],
            [json!("synchronised"), json!("kept")],
        ]
    );
}

/// What another build writes: it has the right hash, and this build cannot read it.
#[derive(Serialize)]
#[serde(transparent)]
struct OfAnotherBuild<const IS_STEP: bool>(Json);

impl<const IS_STEP: bool> Body for OfAnotherBuild<IS_STEP> {
    const KIND: EntryKind = match IS_STEP {
        true => entries::ClockStepped::KIND,
        false => entries::ClockTrustChanged::KIND,
    };
}

impl Site {
    /// Writes an entry in this run of the boot clock.
    fn write(&self, name: &str, body: impl Body) {
        let store = Store::open(&self.folder.store()).unwrap();
        let journal = Journal::start(&store, self.clock.clock(), untrusted(), boot(name), None);
        let mut journal = journal.unwrap().1;
        journal.write(journal.stamps().now(), false, body).unwrap();
    }

    fn spoil(&self, kind: &str) {
        let spoil = "UPDATE base_journal SET at_utc_us = at_utc_us + 1 WHERE kind = ?";
        assert_eq!(self.store().execute(spoil, [kind]).unwrap(), 1);
    }
}

/// What becomes of the journal between two processes.
type Happens<'a> = &'a dyn Fn(&Site);

/// An entry that is there and cannot be read is no leave to look at the chip again. One that is not there is.
#[test]
fn a_chip_counts_again_in_a_boot_only_when_its_first_look_has_no_entry() {
    let away = |site: &Site| {
        let away = "DELETE FROM base_journal WHERE kind = 'node.clock.trust_changed'";
        assert_eq!(site.store().execute(away, []).unwrap(), 1);
    };
    let altered = |site: &Site| site.spoil(CHANGED);
    let another = |change: fn(&mut Json)| {
        move |site: &Site| {
            let mut body = site.bodies(CHANGED).pop().unwrap();
            change(&mut body);
            site.write("first", OfAnotherBuild::<false>(body));
        }
    };
    let unknown = another(|body| body["after"]["reason"] = json!("of_tomorrow"));
    let unknown_wait = another(|body| body["after"]["wait"] = json!("of_tomorrow"));
    let without = another(|body| drop(body.as_object_mut().unwrap().remove("found_at")));
    // The boot was further on than it is.
    let later = another(|body| body["found_at"]["boot_ns"] = json!(u64::MAX));
    let step = |site: &Site| site.write("first", OfAnotherBuild::<true>(json!({})));
    let later_step = |site: &Site| {
        let at = json!({"boot_ns": u64::MAX, "utc_us": 0});
        site.write("first", OfAnotherBuild::<true>(json!({ "found_at": at })));
    };
    let cases: [(Happens<'_>, _); 8] = [
        (&away, TrustReason::BatteryBackedClock),
        (&altered, TrustReason::JournalUnreadable),
        (&unknown, TrustReason::JournalUnreadable),
        (&unknown_wait, TrustReason::JournalUnreadable),
        (&without, TrustReason::JournalUnreadable),
        (&later, TrustReason::JournalUnreadable),
        (&step, TrustReason::JournalUnreadable),
        (&later_step, TrustReason::JournalUnreadable),
    ];
    for (number, (happens, expected)) in cases.into_iter().enumerate() {
        let site = Site::new();
        site.system.says(true);
        drop(site.start("first"));
        happens(&site);
        site.system.says(false);
        site.chip_is_ahead(0);
        let mut node = site.start("first");
        assert_eq!(node.reason(), expected, "{number}");
        site.system.says(true);
        node.look_after(SECOND);
        assert_eq!(node.reason(), TrustReason::Synchronised, "{number}");
    }
}

/// The first look of the boot has no entry, and the clock was set after it by less than a chip may be off.
#[test]
fn a_chip_does_not_count_again_after_a_step() {
    let site = Site::new();
    site.chip_is_ahead(0);
    let mut node = site.begin("first");
    site.move_store(true);
    node.look_after(Duration::ZERO);
    site.move_store(false);
    node.is_set_by(60);
    node.look_after(SECOND);
    assert_eq!(
        (site.bodies(CHANGED).len(), site.bodies(STEPPED).len()),
        (0, 1)
    );
    drop(node);
    let log = Log::new();
    assert_eq!(site.start("first").reason(), TrustReason::JournalUnreadable);
    let why = "how the clock stood before error=it has a step, and not how the clock stood";
    assert_eq!(log.with(why).len(), 1);
}

/// It can be a step of this boot. An entry of a change that comes after it says how the clock stood then.
#[test]
fn a_step_that_cannot_be_read_is_in_the_way_until_there_is_a_change_after_it() {
    for spoil in [
        &(|site: &Site| site.spoil(STEPPED)) as Happens<'_>,
        &|site| site.write("first", OfAnotherBuild::<true>(json!({}))),
    ] {
        let site = Site::new();
        site.chip_is_ahead(0);
        let mut node = site.start("first");
        node.is_set_by(60);
        node.look_after(SECOND);
        drop(node);
        spoil(&site);
        for reason in [TrustReason::JournalUnreadable; 2] {
            assert_eq!(site.start("first").reason(), reason);
        }
        assert_eq!(site.bodies(CHANGED).len(), 2);
        site.chip_is_ahead(0);
        let node = site.start("second");
        assert_eq!(node.reason(), TrustReason::BatteryBackedClock);
    }
}

/// Nothing of it was stored. The next process knows the chip only, and the clocks of the first look.
#[test]
fn a_first_synchronisation_without_an_entry_leaves_the_trust_in_the_chip_unless_it_stepped_the_clock()
 {
    for (by, expected) in [
        (0, TrustReason::BatteryBackedClock),
        (60, TrustReason::Stepped),
    ] {
        let site = Site::new();
        site.chip_is_ahead(0);
        let mut node = site.start("first");
        site.move_store(true);
        node.is_set_by(by);
        site.system.says(true);
        node.look_after(SECOND);
        assert_eq!(node.reason(), TrustReason::Synchronised);
        site.move_store(false);
        assert_eq!(
            (site.bodies(CHANGED).len(), site.bodies(STEPPED).len()),
            (1, 0)
        );
        drop(node);
        site.system.says(false);
        assert_eq!(site.start("first").reason(), expected);
    }
}

/// The chip did not answer the first process of the boot, and has a time from before the journal for the second one.
#[test]
fn a_chip_that_answers_after_a_restart_is_held_against_the_journal() {
    let site = Site::new();
    drop(site.start("first"));
    site.clock.set_civil(noon() - HOUR);
    site.system.chip("rtc0", "1\n", "no number");
    drop(site.start("second"));
    site.chip_is_ahead(0);
    assert_eq!(site.start("second").reason(), TrustReason::BeforeTheJournal);
}
