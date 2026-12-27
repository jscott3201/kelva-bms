//! Everything that the core claims, in one story of one building on a simulated clock.
//!
//! It has three parts, each with a building of its own from the first start on: what a first node does, what goes on when
//! its services die and its clock is set back, and what one node leaves for the next. Each ends with the store read [from
//! outside](crate::outside_checker), and with the whole journal compared with what is written here. In a test beside them the
//! device is on a network of the site.
//!
//! How long the threads of a node take is a matter of the machine, so how many frames pass while the story waits for them is
//! one as well. So the lines have no time of day. The story says how long after the last [moment](Story::moment) the rule
//! read its inputs, and goes on from a frame where that counts.

use std::collections::BTreeMap;
use std::time::{Duration, UNIX_EPOCH};

use bacnet_types::primitives::PropertyValue;
use kelva_base::journal::StoredEntry;
use kelva_base::supervision::faults::{Fault, Injected, put_into};
use kelva_bench_device::{ACTIVE, INACTIVE, Point};
use kelva_node::node::Part;
use kelva_runtime::frame::{Answer, NotEvaluated};
use serde_json::Value as Json;

use crate::building::Building;
use crate::outside_checker::{body, check, entries};
use crate::whole_log::WholeLog;

const FAN: Point = Point::SupplyFanCommand;

/// The priority at which another system commands the fan: the controller's own schedule.
const SCHEDULE: u8 = 16;

const SECOND: Duration = Duration::from_secs(1);
const HOUR: Duration = Duration::from_secs(3600);

/// The time between two frames of the rule.
const PERIOD: Duration = Duration::from_secs(5);

const ANSWERED: &str = "faults.rule.answered";
const PART_CHANGED: &str = "node.part.changed";
const STEPPED: &str = "node.clock.stepped";
const TRUST_CHANGED: &str = "node.clock.trust_changed";

fn is_clear(answer: &Answer) -> bool {
    *answer == Answer::Clear
}

fn is_fault(answer: &Answer) -> bool {
    *answer == Answer::Fault
}

fn has_begun_anew(answer: &Answer) -> bool {
    *answer == Answer::NotEvaluated(NotEvaluated::Restarted)
}

/// A time of day that the body of an entry has, by the boot clock: the entry has the time of both when it was made.
fn at_boot(entry: &StoredEntry, utc_us: &Json) -> Duration {
    let made = entry.civil.duration_since(UNIX_EPOCH).unwrap();
    let before = made - Duration::from_micros(utc_us.as_u64().unwrap());
    entry.monotonic.since_origin() - before
}

/// When the frame of an event read its inputs.
fn read_at(event: &StoredEntry) -> Duration {
    at_boot(event, &body(event)["read_utc_us"])
}

/// The building, everything that its nodes log, and the frames after which the story did something.
struct Story {
    building: Building,
    log: WholeLog,
    /// By the boot clock, since nobody can set that.
    moments: Vec<Duration>,
    /// The last frame before each stop in order, by the same clock.
    stops: Vec<Duration>,
}

impl Story {
    /// The first node has started. The clock of the machine is synchronised.
    async fn begin() -> Self {
        let log = WholeLog::begin();
        let mut building = Building::new().await;
        building.is_synchronised();
        building.start("first").await;
        building.until_the_engine_is_made();
        let mut story = Self {
            building,
            log,
            moments: Vec::new(),
            stops: Vec::new(),
        };
        story.moment();
        story
    }

    /// The story does something now, and the lines say how long after the last frame before it the next ones are.
    fn moment(&mut self) {
        self.moments.push(self.building.last_frame().since_origin());
    }

    /// Waits until the log has so many lines with `words`.
    async fn until_lines(&self, count: usize, words: &str) {
        let has_them = async || (self.log.with(words).len() >= count).then_some(());
        self.building.until(words, has_them).await;
    }

    /// Lets time pass until the journal has an entry of this `kind` for which `is_it` holds.
    async fn until_an_entry(&self, kind: &str, is_it: impl Fn(&Json) -> bool) {
        let store = self.building.store();
        let has_it = async || {
            let mut entries = entries(&store).into_iter();
            entries.find(|it| &*it.kind == kind && is_it(&body(it)))
        };
        self.building.until(kind, has_it).await;
    }

    /// Makes each of these parts panic, and waits until the supervisor has seen that, for this time in all.
    async fn fail<const N: usize>(&self, parts: [(Part, usize); N]) {
        let faults = parts.map(|(part, _)| put_into(part.code(), Fault::Panic));
        for (part, count) in parts {
            let is_down = format!("part={part} before=running after=");
            self.until_lines(count, &is_down).await;
        }
        assert!(faults.iter().all(Injected::is_taken));
    }

    /// The device does something else since the last frame. The clock stands before the next one until the node has read that,
    /// and then goes on.
    async fn the_next_frame_reads(&mut self, is_commanded: bool, proves: bool) {
        self.moment();
        self.building.hold_the_frames().await;
        let read = self.building.until_the_node_reads(is_commanded, proves);
        read.await;
        self.building.let_the_frames_run();
    }

    /// Lets time pass until the rule says what `is_so` takes, right after the frame that says so first. The event need not be
    /// stored yet.
    async fn until_it_says(&self, says: &str, is_so: impl Fn(&Answer) -> bool) {
        self.building.until_it_says(says, is_so).await;
    }

    /// Lets time pass until the rule has begun anew, and until the event of that is stored: a node that is killed right after
    /// it said something has stored nothing of it.
    async fn until_it_has_begun_anew(&self) {
        let says = "not_evaluated";
        let read_at = self.building.until_it_says(says, has_begun_anew).await;
        self.building.until_the_last_event_is(read_at, says).await;
    }

    /// A person's claim is on the device as before, and nothing was sent there since there were so many writes.
    async fn still_holds(&self, claim: &str, writes: usize) {
        self.building.until_the_claim(claim, "applied").await;
        assert!(self.building.fan_is_held_on().await);
        assert_eq!(self.building.writes(), writes);
    }

    /// Stops the node in order. No frame was lost: the log has as many as were due. It says that none was late as well, but
    /// that proves nothing here, because the clock stands until a frame has run.
    async fn stop(&mut self) {
        self.moment();
        self.stops.extend(self.moments.last());
        let frames = self.building.frames();
        let stopped = self.building.stop().await;
        assert!(stopped.is_in_order(), "{stopped:#?}");
        drop(stopped);
        let said = self.log.with("how late the frames started").pop().unwrap();
        let none_late = "0 up to 5 %, 0 up to 10 %, 0 up to 25 %, 0 up to 50 %, 0 later";
        let on_time = format!("frames=\"{frames} up to 1 %, {none_late}\"");
        assert!(said.ends_with(&on_time), "{said}, and not {on_time}");
        assert!(self.building.fans_slot_is_empty().await);
    }

    /// Starts the next node after so much time without one. The first frame finds the engine of the rule.
    async fn start_after(&mut self, away: Duration) {
        self.building.clock.advance(away);
        self.building.start_between_frames("first").await;
        self.building.until_the_engine_is_made();
        self.building.until_the_first_frame().await;
    }

    /// The node has stopped, and its last entry says so. Gives every entry of the store, after everything was checked that
    /// holds for each such store.
    fn ends(&self) -> Vec<StoredEntry> {
        let entries = check(&self.building.store());
        assert_eq!(&*entries.last().unwrap().kind, "node.process.stopped");
        // In a run of its program the rule has a frame each period, and no two at one instant.
        let mut runs = BTreeMap::new();
        for event in entries.iter().filter(|it| &*it.kind == ANSWERED) {
            let it = body(event);
            let since = PERIOD * u32::try_from(it["frame_number"].as_u64().unwrap()).unwrap();
            let run = (event.start, it["run_number"].as_u64());
            let began = *runs.entry(run).or_insert(read_at(event) - since);
            assert_eq!(read_at(event), began + since, "{event:?} {it}");
            assert_eq!(it["run_offset_ms"], 1813, "{it}");
        }
        for event in entries.iter().filter(|it| it.kind.starts_with("faults.")) {
            let it = body(event);
            for lost in ["events_lost", "frames_lost", "frames_refused"] {
                assert_eq!(it[lost], 0, "{lost}: {it}");
            }
        }
        // What nothing here may say. That the log would have it is seen by a line of the supervisor's own thread.
        for words in ["silent", "a scan thread fell behind", "stalled"] {
            assert_eq!(self.log.with(words), [""; 0]);
        }
        assert!(!self.log.with("a part has changed part=loader").is_empty());
        entries
    }

    /// A line for each entry but those of the parts: the number of the start, what happened, and what the story wants to
    /// know of it. For an event that is how long after the last moment its frame was, its session and its run, why the run
    /// began, what became of the state from before, and what the rule said and why.
    fn told(&self, entries: &[StoredEntry]) -> Vec<String> {
        let entries = entries.iter().filter(|it| &*it.kind != PART_CHANGED);
        let line = |entry: &StoredEntry| {
            let (start, words) = (entry.start.unwrap(), self.words(entry));
            let line = format!("{start} {}{words}", entry.kind).replace('"', "");
            // The first frame is due as the first node starts. The loader may have made the engine by then.
            line.replace(
                "not_running loading",
                "not_running warming Fan_On_Off_Status__Supply_Fan never_read",
            )
        };
        entries.map(line).collect()
    }

    /// How long after the last moment before it this is. The first moment is the only one at which the rule says something.
    fn after_a_moment(&self, at: Duration) -> String {
        let moment = self.moments.iter().rev().find(|moment| **moment < at);
        let since = at - *moment.unwrap_or(&self.moments[0]);
        format!("+{} s", since.as_secs_f64())
    }

    fn words(&self, entry: &StoredEntry) -> String {
        let it = body(entry);
        match &*entry.kind {
            "node.process.started" => format!(": {}", it["run_before"]["ended"]),
            "node.process.stopped" => {
                format!(": {}, claims left {}", it["cause"], it["claims_left"])
            }
            "model.revision.published" => format!(": {} {}", it["site_revision"], it["classes"]),
            STEPPED => format!(": {} by {} ms", it["direction"], it["amount_ms"]),
            TRUST_CHANGED => {
                let trusted = |side: &str| it[side]["trusted"].clone();
                format!(
                    ": {} to {} {}",
                    trusted("before"),
                    trusted("after"),
                    it["after"]["reason"]
                )
            }
            ANSWERED => {
                let after = self.after_a_moment(read_at(entry));
                let run = format!("{}.{} {}", it["session"], it["run_number"], it["run_cause"]);
                let state = match it["stored_state_gap_ns"].as_u64() {
                    Some(gap) => format!(
                        " ({} after {:?})",
                        it["stored_state"],
                        Duration::from_nanos(gap)
                    ),
                    None if it["stored_state"] == "not_the_last_stop" => {
                        " (not_the_last_stop)".to_owned()
                    }
                    None => String::new(),
                };
                let why = ["reason", "not_running", "held_input", "held_cause"].map(|key| &it[key]);
                let why = why.into_iter().filter(|it| !it.is_null());
                let why: String = why.map(|it| format!(" {it}")).collect();
                format!(": {after}, {run}{state}: {}{why}", it["answer"])
            }
            "faults.rule.stopped" => {
                let last = at_boot(entry, &it["last_evaluated_utc_us"]);
                match self.stops.iter().position(|frame| *frame == last) {
                    Some(stop) => format!(": last answer right before stop {}", stop + 1),
                    None => format!(": last answer at {last:?}, and not in {:?}", self.stops),
                }
            }
            _ => String::new(),
        }
    }
}

/// What the journal has of one part, whose entries are told by a thread of their own: a failure at once, and that the part is
/// back a minute after that. So the frames that pass meanwhile say where among the others that one is.
fn told_of(part: Part, entries: &[StoredEntry]) -> Vec<String> {
    let bodies = entries
        .iter()
        .filter(|it| &*it.kind == PART_CHANGED)
        .map(body);
    let line = |it: Json| {
        let line = format!("{} to {}: {}", it["before"], it["after"], it["cause"]);
        line.replace('"', "")
    };
    bodies
        .filter(|it| it["part"] == part.code())
        .map(line)
        .collect()
}

/// Compares the journal with [its beginning](FIRST_START) and with what is `written` after that. Fails with the first line
/// that is not as it was written, and with the lines before it.
///
/// The [first answer](TRUSTED) on the clock is stored by a thread beside the start, so its place there is a matter of the
/// machine. It has to be there once.
fn is_told_as(entries: &[StoredEntry], story: &Story, written: &[&str]) {
    let mut told = story.told(entries);
    let written = [&FIRST_START[..], written].concat();
    let trusted = told.iter().position(|line| line == TRUSTED).unwrap();
    let place = written.iter().position(|line| *line == TRUSTED).unwrap();
    let trusted = told.remove(trusted);
    told.insert(place, trusted);
    let pairs = told.iter().zip(&written);
    let same = pairs.take_while(|(told, written)| told == written).count();
    let next = (told.get(same).map(|it| &**it), written.get(same).copied());
    assert_eq!(next, (None, None), "after {:#?}", &told[..same]);
}

const TRUSTED: &str = "1 node.clock.trust_changed: null to true synchronised";

/// How the journal of each building begins.
const FIRST_START: [&str; 10] = [
    "1 node.process.started: first_start",
    "1 node.zone_data.changed",
    TRUSTED,
    "1 model.draft.opened",
    "1 model.revision.published: 1 {additive:4,control:3}",
    "1 node.file_authority.changed",
    "1 runtime.program.stored",
    "1 runtime.binding.stored",
    // The device answers its first read after the first frame.
    "1 faults.rule.answered: +0 s, 1.1 load: not_evaluated not_running warming Fan_On_Off_Status__Supply_Fan never_read",
    "1 faults.rule.answered: +5 s, 1.2 inputs_back: not_evaluated restarted",
];

#[tokio::test(start_paused = true)]
async fn a_first_node_finds_a_fault_and_its_end_and_a_person_commands_the_fan_and_lets_go_of_it() {
    let mut story = Story::begin().await;
    let api = format!("INFO the API listens api={}", story.building.api());
    assert_eq!(story.log.one_with("the API listens"), api);
    let in_force = "this site revision is in force revision=1 published_by=\"the node file\"";
    story.log.one_with(in_force);

    // The rule warms up and runs. The fan is commanded on and does not prove, and then nobody commands it any more.
    story.until_it_says("clear", is_clear).await;
    let device = &story.building.device;
    device.hold_fan_status_off().await.unwrap();
    device.write_slot(FAN, SCHEDULE, ACTIVE).await.unwrap();
    story.the_next_frame_reads(true, false).await;
    story.until_it_says("fault", is_fault).await;
    let device = &story.building.device;
    device.release_fan_status().await.unwrap();
    let nothing = PropertyValue::Null;
    device.write_slot(FAN, SCHEDULE, nothing).await.unwrap();
    story.the_next_frame_reads(false, false).await;
    story.until_it_says("clear", is_clear).await;

    // A person commands the fan and releases it. The second claim stays until the node stops.
    let claim = story.building.turn_on_the_fan("one").await;
    assert_eq!(story.building.device.value(FAN).await.unwrap(), ACTIVE);
    story.building.release(&claim).await;
    assert_eq!(story.building.device.value(FAN).await.unwrap(), INACTIVE);
    let claim = story.building.turn_on_the_fan("two").await;
    story.still_holds(&claim, 3).await;

    story.stop().await;
    assert_eq!(story.building.writes(), 4);
    let entries = story.ends();
    let what_happens = [
        "1 faults.rule.answered: +20 s, 1.2 inputs_back: clear",
        "1 faults.rule.answered: +20 s, 1.2 inputs_back: fault",
        "1 faults.rule.answered: +5 s, 1.2 inputs_back: clear",
        "1 faults.rule.stopped: last answer right before stop 1",
        // The stop says once more that the clock is trusted, for the next start.
        "1 node.clock.trust_changed: true to true synchronised",
        "1 node.process.stopped: asked, claims left 0",
    ];
    is_told_as(&entries, &story, &what_happens);
    let of_parts = entries.iter().filter(|it| &*it.kind == PART_CHANGED);
    assert_eq!(of_parts.count(), 0);
}

#[tokio::test(start_paused = true)]
async fn the_core_goes_on_while_its_services_die_and_the_journal_keeps_its_order_when_the_clock_is_set_back()
 {
    let mut story = Story::begin().await;
    // A person's claim is there until the node stops, and the fan proves. Before the device has answered the node takes none.
    story.building.until_the_node_reads(false, false).await;
    let claim = story.building.turn_on_the_fan("one").await;
    let writes = 1;

    // The loader and the API die while the rule warms up. The clock stands before the next frame until the story goes on.
    story.building.hold_the_frames().await;
    story.fail([(Part::Loader, 1)]).await;
    story.fail([(Part::Api, 1)]).await;
    // The supervisor has looked again since, and the second that the loader has to wait is not over.
    let again = "part=loader before=backing_off after=starting";
    assert_eq!(story.log.with(again), [""; 0]);
    story.building.run_a_frame().await;
    story.building.run_a_frame().await;
    let is_back = "the API takes connections again";
    story.until_lines(1, is_back).await;
    story.still_holds(&claim, writes).await;
    story.fail([(Part::Loader, 2)]).await;
    story.building.let_the_frames_run();
    story.until_it_says("clear", is_clear).await;

    // The fan does not prove any more. That is a fault in the fourth frame from now, and nobody is there to record it: the
    // recorder dies right before that frame, and is started again a second later at the earliest.
    story.building.device.hold_fan_status_off().await.unwrap();
    story.the_next_frame_reads(true, false).await;
    story.building.run_a_frame().await;
    story.fail([(Part::Loader, 3)]).await;
    story.building.run_a_frame().await;
    story.building.run_a_frame().await;
    story.fail([(Part::Loader, 4), (Part::Recorder, 1)]).await;
    story.log.one_with("a part is parked and stays down");
    story.building.frames_are_recorded(false);
    story.building.run_a_frame().await;
    let is_back = "part=event recorder before=starting after=running";
    story.until_lines(2, is_back).await;
    story.building.frames_are_recorded(true);
    story.building.let_the_frames_run();
    let is_the_fault = |it: &Json| it["session"] == 2 && it["answer"] == "fault";
    story.until_an_entry(ANSWERED, is_the_fault).await;
    story.still_holds(&claim, writes).await;

    // A person sets the clock back by an hour while nothing synchronises it. After that the fan proves again.
    story.building.is_set_back(HOUR, false);
    let is_lost = |it: &Json| it["after"]["trusted"] == false;
    story.until_an_entry(TRUST_CHANGED, is_lost).await;
    story.building.until_the_next_frame().await;
    story.building.device.release_fan_status().await.unwrap();
    story.the_next_frame_reads(true, true).await;
    story.until_it_says("clear", is_clear).await;
    story.building.is_synchronised();
    let is_regained =
        |it: &Json| it["before"]["trusted"] == false && it["after"]["trusted"] == true;
    story.until_an_entry(TRUST_CHANGED, is_regained).await;
    story.still_holds(&claim, writes).await;

    story.stop().await;
    assert_eq!(story.building.writes(), writes + 1);
    let entries = story.ends();
    let what_happens = [
        "1 faults.rule.answered: +20 s, 1.2 inputs_back: clear",
        // The recorder that is back has the frame of its own instant, in a session of its own, and the run of the rule is the
        // same.
        "1 faults.rule.answered: +20 s, 2.2 inputs_back: fault",
        // The clock is set back.
        "1 node.clock.stepped: back by 3600000 ms",
        "1 node.clock.trust_changed: true to false stepped",
        "1 faults.rule.answered: +5 s, 2.2 inputs_back: clear",
        "1 node.clock.trust_changed: false to true synchronised",
        "1 faults.rule.stopped: last answer right before stop 1",
        "1 node.clock.trust_changed: true to true synchronised",
        "1 node.process.stopped: asked, claims left 0",
    ];
    is_told_as(&entries, &story, &what_happens);
    let is_the_step = |two: &&[StoredEntry]| &*two[1].kind == STEPPED;
    let around = entries.windows(2).find(is_the_step).unwrap();
    assert!(around[1].civil < around[0].civil, "{around:?}");

    let failed = "running to backing_off: ended_unasked";
    let failed_again = "backing_off to backing_off: ended_unasked";
    let parked = "backing_off to parked: too_many_failures";
    let loader = [failed, failed_again, failed_again, parked];
    assert_eq!(told_of(Part::Loader, &entries), loader);
    for part in [Part::Api, Part::Recorder] {
        let is_back = "backing_off to running: started";
        assert_eq!(told_of(part, &entries), [failed, is_back], "{part}");
    }
    let of_parts = entries.iter().filter(|it| &*it.kind == PART_CHANGED);
    assert_eq!(of_parts.count(), 8);
}

#[tokio::test(start_paused = true)]
async fn the_next_node_goes_on_with_what_the_last_one_left_and_says_what_it_does_not_go_on_with() {
    let mut story = Story::begin().await;
    let is_answered = |it: &Json| it["answer"] == "clear";
    story.until_an_entry(ANSWERED, is_answered).await;
    // What synchronises the clock sets it back by an hour, so the node trusts it as before.
    story.building.is_set_back(HOUR, true);
    story.until_an_entry(STEPPED, |_| true).await;
    // So the last answer of this node is later than its last event.
    story.building.until_the_next_frame().await;

    // The next frame is five seconds after the last one, and the rule goes on.
    story.stop().await;
    story.start_after(SECOND).await;
    story.until_it_says("clear", is_clear).await;
    story.building.until_the_next_frame().await;

    // It is ten seconds after that, and the rule starts fresh.
    story.stop().await;
    story.start_after(6 * SECOND).await;
    story.until_it_has_begun_anew().await;

    // A node is killed that holds the fan, and the next one has another file. That one is killed too, and the old file is back.
    let claim = story.building.turn_on_the_fan("one").await;
    for has_a_setpoint in [true, false] {
        story.building.until_the_next_frame().await;
        story.moment();
        story.building.kill();
        story.building.site.has_a_setpoint = has_a_setpoint;
        story.start_after(SECOND).await;
        story.until_it_has_begun_anew().await;
        story.still_holds(&claim, 1).await;
    }
    let point = "point \\\"pt_00000000000c1g60r30c1g60r3\\\"";
    for (revision, change) in [(2, "new"), (3, "removed")] {
        let says = format!("the node file has changed the site revision={revision}");
        let says = story.log.one_with(&says);
        assert!(
            says.ends_with(&format!("change=\"{change} {point}\"")),
            "{says}"
        );
    }
    story.stop().await;
    assert_eq!(story.building.writes(), 2);

    let entries = story.ends();
    let what_is_left = [
        "1 faults.rule.answered: +20 s, 1.2 inputs_back: clear",
        "1 node.clock.stepped: back by 3600000 ms",
        "1 faults.rule.stopped: last answer right before stop 1",
        "1 node.clock.trust_changed: true to true synchronised",
        "1 node.process.stopped: asked, claims left 0",
        // It is earlier than most of the entries before it say, and the rule goes by the boot clock. Its first frame has no
        // answer, because nobody watched the time before it.
        "2 node.process.started: stopped",
        "2 faults.rule.answered: +5 s, 2.1 restored (restored after 5s): not_evaluated restarted",
        "2 faults.rule.answered: +10 s, 2.1 restored (restored after 5s): clear",
        "2 faults.rule.stopped: last answer right before stop 2",
        "2 node.clock.trust_changed: true to true synchronised",
        "2 node.process.stopped: asked, claims left 0",
        // An instant of the rule has passed without a node.
        "3 node.process.started: stopped",
        "3 faults.rule.answered: +10 s, 3.1 load (gap_too_long after 10s): not_evaluated restarted",
        // It was killed, and the file has a point more.
        "4 node.process.started: without_notice",
        "4 model.draft.opened",
        "4 model.revision.published: 2 {additive:1}",
        "4 faults.rule.answered: +5 s, 4.1 load (not_the_last_stop): not_evaluated restarted",
        // It was killed too, and the file is as it was.
        "5 node.process.started: without_notice",
        "5 model.draft.opened",
        "5 model.revision.published: 3 {binding_basis:1}",
        "5 faults.rule.answered: +5 s, 5.1 load (not_the_last_stop): not_evaluated restarted",
        // No rule has said fault or clear since the second start, because each of them began anew and was cut off.
        "5 faults.rule.stopped: last answer right before stop 2",
        "5 node.clock.trust_changed: true to true synchronised",
        "5 node.process.stopped: asked, claims left 0",
    ];
    is_told_as(&entries, &story, &what_is_left);
    assert_eq!(entries.len(), FIRST_START.len() + what_is_left.len());
    let published = entries
        .iter()
        .filter(|it| &*it.kind == "model.revision.published");
    let digests: Vec<_> = published.map(|it| body(it)["digest"].clone()).collect();
    assert!(
        digests[0] == digests[2] && digests[0] != digests[1],
        "{digests:?}"
    );
}

/// The device answers every read, so it is there. It is on the link in memory, and no machine has its address.
#[tokio::test(start_paused = true)]
async fn a_device_off_loopback_is_read_and_a_command_to_it_is_refused_and_nothing_is_written() {
    let mut building = Building::new().await;
    building.move_off_loopback();
    building.start("first").await;
    building
        .until_it_says("not_evaluated", has_begun_anew)
        .await;
    let (status, refused) = building.command_the_fan("one").await;
    assert_eq!((status, &refused["code"]), (403, &"not_on_loopback".into()));
    building.until_it_says("clear", is_clear).await;
    let stopped = building.stop().await;
    assert!(stopped.is_in_order(), "{stopped:#?}");
    assert_eq!(building.writes(), 0);
    let slots = building.device.priority_array(FAN).await.unwrap();
    assert_eq!(slots, [const { PropertyValue::Null }; 16]);
}
