//! What the journal, the log and everybody who asks have of the clock, over the looks and the starts of a node.

mod answers;
mod restarts;
mod shared;
mod walk;
mod whole;

use std::fs;
use std::slice::from_ref;
use std::sync::mpsc::channel;
use std::time::Instant;

use kelva_base::clock::trust::{ClockEvent, ClockState, ClockStep, TrustReason};
use kelva_base::clock::{MonotonicTime, SimulatedClock};
use kelva_base::store::Store;
use rusqlite::Connection;
use serde_json::{Value as Json, json};

use super::entries::StepReason;
use super::judge::Known;
use super::*;
use crate::node::Part;
use crate::node::entries::tests::ByHand;
use crate::node::journal::Journal;
use crate::node::start::TABLES;
use crate::node::tests::building::{Folder, Log, SECOND, System, boot};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

const STEPPED: &str = "node.clock.stepped";
const CHANGED: &str = "node.clock.trust_changed";

fn noon() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// A step of the clock and a change of the trust in it, for entries that need no clock.
pub fn a_step_and_a_change() -> (Steps, Change) {
    let at = Clocks {
        boot: MonotonicTime::from_origin(Duration::ZERO),
        civil: noon(),
    };
    let step = ClockStep {
        by: MINUTE,
        is_forward: true,
    };
    let now = Known {
        state: ClockState {
            reason: TrustReason::CannotSay,
            wait: BootWait::Waiting,
        },
        first_look: at.boot,
        last_sync: None,
        last: at,
        was_stepped: false,
    };
    (
        Steps::of((step, StepReason::ClockSet), at),
        Change::none(now),
    )
}

/// Somebody sets the clock forward by so many seconds, or back.
fn set_by(clock: &SimulatedClock, seconds: i64) {
    let now = clock.clock().now().civil();
    let by = Duration::from_secs(seconds.unsigned_abs());
    clock.set_civil(if seconds < 0 { now - by } else { now + by });
}

/// A box, whose clock is not synchronised and which has no clock chip yet.
struct Site {
    folder: Folder,
    system: System,
    clock: SimulatedClock,
    first_look: FirstLook,
}

/// A process of the node on it, as far as it watches the clock. It stores its entries when it looks.
struct Process {
    clock: SimulatedClock,
    watch: Watch,
    entries: Option<Entries>,
    by_hand: ByHand,
}

impl Site {
    fn new() -> Self {
        let folder = Folder::new();
        let system = System::in_folder(&folder);
        system.says(false);
        Self {
            folder,
            system,
            clock: SimulatedClock::starting_at(noon()),
            first_look: FirstLook::default(),
        }
    }

    /// The clock chip that the system took its time from is ahead of the system clock by so many seconds.
    fn chip_is_ahead(&self, seconds: i64) {
        let now = self.clock.clock().now().civil();
        let now = now.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let now = now.strict_add_signed(seconds);
        self.system.chip("rtc0", "1\n", &format!("{now}\n"));
    }

    /// Starts one, up to the first look, which has nothing stored yet.
    fn begin(&self, name: &str) -> Process {
        let store = Store::open(&self.folder.store()).unwrap();
        let mut writer = store.writer(&TABLES).unwrap();
        let (clock, boot) = (self.clock.clock(), boot(name));
        let watch = Watch::begin(
            self.system.timekeeping(),
            clock.clone(),
            &boot,
            &mut writer,
            &self.first_look,
        );
        let journal = Journal::start(&store, clock.clone(), watch.trust(), boot, None);
        let (entries, by_hand) = ByHand::start(journal.unwrap().1, clock);
        Process {
            clock: self.clock.clone(),
            watch,
            entries: Some(entries),
            by_hand,
        }
    }

    fn start(&self, name: &str) -> Process {
        let mut process = self.begin(name);
        process.look_after(Duration::ZERO);
        process
    }

    fn store(&self) -> Connection {
        Connection::open(self.folder.store()).unwrap()
    }

    /// The bodies of the entries of this kind.
    fn bodies(&self, kind: &str) -> Vec<Json> {
        let store = self.store();
        let bodies = "SELECT body FROM base_journal WHERE kind = ? ORDER BY sequence";
        let mut bodies = store.prepare(bodies).unwrap();
        let bodies = bodies.query_map([kind], |row| row.get::<_, String>(0));
        let bodies = bodies.unwrap().map(Result::unwrap);
        bodies
            .map(|body| serde_json::from_str(&body).unwrap())
            .collect()
    }

    /// The reasons before and after in each entry of the trust.
    fn reasons(&self) -> Vec<[Json; 2]> {
        let changes = self.bodies(CHANGED).into_iter();
        let reasons = changes.map(|body| ["before", "after"].map(|of| body[of]["reason"].clone()));
        reasons.collect()
    }

    /// Takes the store away, or brings it back.
    fn move_store(&self, is_away: bool) {
        let (here, away) = (self.folder.store(), self.folder.0.join("away"));
        let (from, to) = if is_away { (here, away) } else { (away, here) };
        fs::rename(from, to).unwrap();
    }
}

impl Process {
    /// Looks once when this much time has passed, and stores what is to be stored.
    fn look_after(&mut self, time: Duration) {
        self.clock.advance(time);
        self.watch.look(&mut self.entries);
        while self.by_hand.store_next().is_some() {}
    }

    fn is_set_by(&self, seconds: i64) {
        set_by(&self.clock, seconds);
    }

    fn reason(&self) -> TrustReason {
        self.watch.trust().now().reason
    }
}

#[test]
fn ten_steps_in_a_minute_have_one_entry_and_then_one_with_the_count_and_the_sum() {
    let site = Site::new();
    let mut node = site.start("first");
    for by in [10, 20, -5, 3, 4, 5, 6, 7, 8, -90] {
        node.is_set_by(by);
        node.look_after(SECOND);
    }
    let first = json!({
        "direction": "forward", "amount_ms": 10_000, "reason": "clock_set",
        "found_at": {"boot_ns": 1_000_000_000, "utc_us": 1_800_000_011_000_000_u64},
        "held_back": 0, "sum_ms": 10_000, "not_stored_before": 0,
    });
    assert_eq!(site.bodies(STEPPED), from_ref(&first));
    // The first one was made a second after the first look, and the minute begins with it.
    node.look_after(50 * SECOND);
    assert_eq!(site.bodies(STEPPED).len(), 1);
    node.look_after(SECOND);
    let second = json!({
        "direction": "back", "amount_ms": 90_000, "reason": "clock_set",
        "found_at": {"boot_ns": 10_000_000_000_u64, "utc_us": 1_799_999_978_000_000_u64},
        "held_back": 9, "sum_ms": -42_000, "not_stored_before": 0,
    });
    assert_eq!(site.bodies(STEPPED), [first, second]);
    node.look_after(HOUR);
    assert_eq!(site.bodies(STEPPED).len(), 2);
}

#[test]
fn a_change_of_the_trust_has_both_states_and_the_last_synchronisation_and_waits_for_the_minute() {
    let site = Site::new();
    let mut node = site.start("first");
    site.system.says(true);
    node.look_after(SECOND);
    site.system.says(false);
    node.look_after(SECOND);
    let waits = json!({
        "trusted": false, "reason": "no_battery_backed_clock", "wait": "waiting",
    });
    let first = json!({
        "before": null, "after": waits, "last_synchronisation": null,
        "found_at": {"boot_ns": 0, "utc_us": 1_800_000_000_000_000_u64},
        "first_look_ns": 0, "held_back": 0, "not_stored_before": 0,
    });
    assert_eq!(site.bodies(CHANGED), from_ref(&first));
    node.look_after(58 * SECOND);
    let second = json!({
        "before": waits,
        "after": {"trusted": true, "reason": "kept", "wait": "trusted"},
        "last_synchronisation": {"boot_ns": 1_000_000_000, "utc_us": 1_800_000_001_000_000_u64},
        "found_at": {"boot_ns": 2_000_000_000, "utc_us": 1_800_000_002_000_000_u64},
        "first_look_ns": 0, "held_back": 2, "not_stored_before": 0,
    });
    assert_eq!(site.bodies(CHANGED), [first, second]);
}

/// The chip and the clock are set by hand after the no, and the process is started again.
#[test]
fn the_first_look_of_a_boot_has_an_entry_also_for_a_no_and_a_process_of_this_boot_goes_on_from_it()
{
    let site = Site::new();
    site.chip_is_ahead(-7200);
    drop(site.start("first"));
    let no = [Json::Null, json!("chip_differs")];
    assert_eq!(site.reasons(), from_ref(&no));
    site.chip_is_ahead(0);
    let node = site.start("first");
    assert_eq!(node.reason(), TrustReason::ChipDiffers);
    assert_eq!(site.reasons(), from_ref(&no));
    drop(node);
    let node = site.start("second");
    assert_eq!(node.reason(), TrustReason::BatteryBackedClock);
    let yes = [Json::Null, json!("battery_backed_clock")];
    assert_eq!(site.reasons(), [no, yes]);
    let stamps = "SELECT group_concat(clock_trusted, '') FROM base_journal \
                  WHERE kind = 'node.process.started'";
    let stamps: String = site
        .store()
        .query_row(stamps, [], |row| row.get(0))
        .unwrap();
    assert_eq!(
        stamps, "001",
        "the entry of the start comes after the first look"
    );
}

#[test]
fn a_process_knows_when_the_clock_was_synchronised_last_before_it() {
    for at in [noon(), UNIX_EPOCH - HOUR] {
        let site = Site::new();
        site.clock.set_civil(at);
        site.system.says(true);
        drop(site.start("first"));
        site.system.says(false);
        site.clock.advance(MINUTE);
        assert_eq!(site.start("first").reason(), TrustReason::Kept);
        let [first, second] = &site.bodies(CHANGED)[..] else {
            panic!("the first look and the change have an entry each")
        };
        let last = "last_synchronisation";
        let expected = match at.duration_since(UNIX_EPOCH) {
            Ok(_) => 1_800_000_000_000_000_i64,
            Err(_) => -3_600_000_000,
        };
        assert_eq!(first[last]["utc_us"], expected);
        assert_eq!(
            (&second[last], first[last].is_object()),
            (&first[last], true)
        );
    }
}

/// The chip answers a minute after the first look, and that has an entry of its own.
#[test]
fn the_wait_ends_two_minutes_after_the_first_look_of_the_boot_for_the_next_process_too() {
    let site = Site::new();
    site.system.chip("rtc0", "1\n", "no number");
    let mut node = site.start("first");
    site.chip_is_ahead(-7200);
    site.clock.advance(MINUTE);
    // Another thread reads the chip.
    let began = Instant::now();
    while node.reason() == TrustReason::ChipUnreadable && began.elapsed() < 30 * SECOND {
        std::thread::sleep(Duration::from_millis(1));
        node.look_after(Duration::ZERO);
    }
    assert_eq!(node.reason(), TrustReason::ChipDiffers);
    assert_eq!(site.reasons().len(), 2);
    drop(node);
    site.clock.advance(MINUTE);
    let state = site.start("first").watch.trust().now();
    assert_eq!(state.reason, TrustReason::ChipDiffers);
    assert_eq!(state.wait, BootWait::Untrusted);
}

/// The time service set the clock before it said that the clock is synchronised, so that step takes no trust away.
#[test]
fn a_step_that_came_before_the_trust_does_not_end_it_after_a_restart() {
    let site = Site::new();
    let mut node = site.start("first");
    node.is_set_by(10);
    site.system.says(true);
    node.look_after(MINUTE);
    drop(node);
    assert_eq!(site.bodies(STEPPED).len(), 1);
    site.system.says(false);
    assert_eq!(site.start("first").reason(), TrustReason::Kept);
}

/// The step of the start that it belongs to is at the disk before that and after it.
#[test]
fn a_start_that_waits_too_long_blames_the_clock_only_while_its_first_look_goes_on() {
    let site = Site::new();
    let blames = |look: &FirstLook| {
        let why = look.or_the_disk(StartFailed::NoAnswer(Part::Store));
        matches!(why, StartFailed::Clock)
    };
    let (tell, told) = channel();
    let meanwhile = site.first_look.clone();
    site.system
        .after_an_answer(move || tell.send(blames(&meanwhile)).unwrap());
    let before = blames(&site.first_look);
    let _node = site.begin("first");
    let after = blames(&site.first_look);
    assert_eq!((before, told.recv(), after), (false, Ok(true), false));
}

/// A chip on a bus that is stuck. The supervisor looks, and a part that hangs is found by nobody else.
#[test]
#[cfg(unix)]
fn a_clock_chip_that_hangs_keeps_no_look_waiting_after_the_first() {
    let site = Site::new();
    let pipe = site.system.chip_that_hangs("rtc0");
    let mut node = site.begin("first");
    let began = Instant::now();
    for _ in 0..20 {
        node.watch.look(&mut None);
    }
    assert!(began.elapsed() < 10 * LONGEST_READ);
    assert_eq!(node.reason(), TrustReason::ChipUnreadable);
    fs::write(pipe, "0\n").unwrap();
}

/// An entry of the first boot has a time that is years off. Entries of this boot have one that is an hour late.
#[test]
fn a_battery_backed_clock_is_held_against_the_newest_entry_by_number_of_an_earlier_boot() {
    let site = Site::new();
    let years = 5 * 366 * 24 * HOUR;
    site.clock.set_civil(noon() + years);
    drop(site.start("first"));
    site.clock.set_civil(noon());
    drop(site.start("second"));
    // The entry of the first look is not stored, and that of the start is.
    site.clock.set_civil(noon() + HOUR);
    drop(site.begin("third"));
    site.clock.set_civil(noon());
    site.chip_is_ahead(0);
    assert_eq!(
        site.start("third").reason(),
        TrustReason::BatteryBackedClock
    );
    site.clock.set_civil(noon() - 31 * MINUTE);
    site.chip_is_ahead(0);
    assert_eq!(site.start("fourth").reason(), TrustReason::BeforeTheJournal);
}

/// The entry of the start is there, and that of the first look is not. So the next process of this boot looks again.
#[test]
fn no_clock_chip_is_trusted_when_the_newest_entry_of_an_earlier_boot_is_damaged() {
    let site = Site::new();
    site.chip_is_ahead(0);
    drop(site.start("first"));
    drop(site.begin("second"));
    let newest = "UPDATE base_journal SET at_utc_us = at_utc_us + 1 WHERE sequence = \
                  (SELECT max(sequence) FROM base_journal WHERE boot = 'first')";
    assert_eq!(site.store().execute(newest, []).unwrap(), 1);
    let node = site.start("second");
    assert_eq!(node.reason(), TrustReason::JournalUnreadable);
}

#[test]
fn a_step_while_no_process_ran_is_told_once_and_ends_the_trust_in_a_clock_that_runs_free() {
    let site = Site::new();
    site.system.says(true);
    let mut node = site.start("first");
    site.system.says(false);
    node.look_after(MINUTE);
    assert_eq!(node.reason(), TrustReason::Kept);
    node.is_set_by(-60);
    drop(node);
    site.clock.advance(MINUTE);
    let mut node = site.start("first");
    assert_eq!(node.reason(), TrustReason::Stepped);
    let told = site.bodies(STEPPED);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["sum_ms"], -60_000);
    assert_eq!(told[0]["reason"], "while_the_node_was_down");
    node.look_after(MINUTE);
    drop(node);
    let mut node = site.start("first");
    assert_eq!(node.reason(), TrustReason::Stepped);
    assert_eq!(site.bodies(STEPPED).len(), 1);
    node.is_set_by(60);
    node.look_after(SECOND);
    assert_eq!(site.bodies(STEPPED)[1]["reason"], "clock_set");
}

/// The change that follows from the step was held back when the process was killed. When that is a synchronisation, the step has
/// a trusted entry, and nothing says why.
#[test]
fn a_step_that_is_told_ends_the_trust_also_when_the_change_has_no_entry() {
    for (is_synchronised, now) in [
        (false, TrustReason::Stepped),
        (true, TrustReason::Synchronised),
    ] {
        let site = Site::new();
        site.chip_is_ahead(0);
        let mut node = site.start("first");
        node.is_set_by(60);
        site.system.says(is_synchronised);
        node.look_after(SECOND);
        assert_eq!(node.reason(), now);
        let first = [Json::Null, json!("battery_backed_clock")];
        assert_eq!(site.reasons(), [first]);
        drop(node);
        site.system.says(false);
        assert_eq!(site.start("first").reason(), TrustReason::Stepped);
        assert_eq!(site.bodies(STEPPED).len(), 1);
    }
}

/// A step is over. What the trust is has to be in the journal, because the next process goes on from there.
#[test]
fn a_step_that_the_store_refused_is_counted_in_the_next_and_the_trust_is_tried_again() {
    let site = Site::new();
    let log = Log::new();
    let mut node = site.start("first");
    site.move_store(true);
    node.is_set_by(10);
    site.system.says(true);
    node.look_after(MINUTE);
    site.move_store(false);
    node.look_after(MINUTE);
    assert_eq!(
        site.bodies(STEPPED),
        Vec::<Json>::new(),
        "nobody tries it again"
    );
    let of_trust = site.bodies(CHANGED).pop().unwrap();
    assert_eq!(of_trust["after"]["reason"], "synchronised");
    assert_eq!(of_trust["held_back"], 1);
    assert_eq!(of_trust["not_stored_before"], 1);
    node.is_set_by(-4);
    node.look_after(SECOND);
    let expected = json!({
        "direction": "back", "amount_ms": 4_000, "reason": "clock_set",
        "found_at": {"boot_ns": 121_000_000_000_u64, "utc_us": 1_800_000_127_000_000_u64},
        "held_back": 1, "sum_ms": 6_000, "not_stored_before": 1,
    });
    assert_eq!(site.bodies(STEPPED), [expected]);
    for of in ["the steps of the clock", "the trust in the clock"] {
        let missed = format!("the journal misses an entry of the clock of=\"{of}\"");
        assert_eq!(log.with(&missed).len(), 1, "{of}");
        let again = format!("the journal has an entry of the clock again of=\"{of}\" refused=1");
        assert_eq!(log.with(&again).len(), 1, "{of}");
    }
}

#[test]
fn each_step_and_each_change_has_a_line_and_what_no_entry_has_at_the_end_has_one_too() {
    let site = Site::new();
    let log = Log::new();
    let mut node = site.start("first");
    node.is_set_by(10);
    node.look_after(SECOND);
    node.is_set_by(-20);
    site.system.says(true);
    node.look_after(SECOND);
    node.look_after(SECOND);
    let stepped = log.with("the clock was stepped");
    let [first, second] = &stepped[..] else {
        panic!("{stepped:?}")
    };
    assert!(
        first.ends_with("direction=\"forward\" amount_ms=10000 reason=\"clock_set\""),
        "{first}"
    );
    let words = "direction=\"back\" amount_ms=20000 reason=\"first_synchronisation\"";
    assert!(second.ends_with(words), "{second}");
    assert_eq!(log.with("INFO the clock is not trusted yet").len(), 1);
    assert_eq!(log.with("INFO the clock is trusted").len(), 1);
    node.watch.tell_of_the_untold();
    assert_eq!(
        log.with("the last steps of the clock have no entry in the journal count=1")
            .len(),
        1
    );
    let trust = "the last changes of the trust in the clock have no entry in the journal count=1";
    assert_eq!(log.with(trust).len(), 1);
}

#[test]
fn a_step_forward_is_told_to_whoever_listens_for_lost_time_and_a_step_back_is_not() {
    let site = Site::new();
    let mut node = site.start("first");
    let (tell, told) = channel();
    let listener = move |before, after| tell.send((before, after)).unwrap();
    node.watch.on_time_lost(listener);
    let mut follower = node.watch.trust().follow();
    node.is_set_by(-3600);
    node.look_after(SECOND);
    assert_eq!(told.try_iter().count(), 0);
    let before = node.clock.clock().now();
    node.is_set_by(3600);
    site.system.says(true);
    node.look_after(SECOND);
    let after = node.clock.clock().now();
    assert_eq!(told.try_iter().collect::<Vec<_>>(), [(before, after)]);
    let (events, missed) = follower.take();
    let steps = events
        .iter()
        .filter(|event| matches!(event, ClockEvent::Stepped(_)));
    assert_eq!((steps.count(), events.len(), missed), (2, 3, 0));
}

#[test]
fn why_the_system_cannot_say_is_in_the_log_once() {
    let site = Site::new();
    let log = Log::new();
    let cannot_say = System::in_folder(&site.folder);
    let mut node = Site {
        system: cannot_say,
        ..site
    }
    .start("first");
    for _ in 0..3 {
        node.look_after(SECOND);
    }
    assert_eq!(node.reason(), TrustReason::CannotSay);
    let lines = log.with("the system cannot say whether its clock is synchronised");
    assert_eq!(lines.len(), 1, "{lines:?}");
}
