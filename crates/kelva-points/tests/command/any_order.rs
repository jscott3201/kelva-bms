//! Whatever happens in whatever order: requests, releases, requests that are lost or late, lost answers,
//! silence, an exchange of the device, a device that rounds or is slow to show what it took, other writers,
//! a disk that fails, lost time, crashes and restarts, and the wait for the clock after one of the machine. On two
//! points of one device.
//!
//! The [wire](crate::wire) checks every request that writes when it leaves the node, and it knows who wrote
//! what a slot holds, which the node cannot. After each event the node is asked what it knows, and that is
//! compared with the ledger, with the requests and with the slots: **a value that the node wrote is in a slot
//! only while a claim of the node on that point is open.** And while the node waits for its clock, no claim from before
//! the machine started ends for the sake of time, but each does when the node has waited for as long as it may. At the
//! end everything works again, and nothing may be left of what was in doubt.
//!
//! An order that broke something once is a test of its own in [`known_orders`](crate::known_orders).
//!
//! More cases than the gate runs, and the same ones again:
//! `PROPTEST_CASES=20000 PROPTEST_RNG_SEED=1 cargo test -p kelva-points --test command any_order`.
//! Two tests share the cases, so that neither takes long. A seed gives each of them cases of its own: the second one
//! turns every bit of it round, because with the same seed both would try the same orders.

mod events;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_base::clock::MonotonicTime;
use kelva_base::clock::trust::{BootWait, SimulatedTrust};
use kelva_bench_device::{Point as Simulated, SimulatedDevice};
use kelva_points::command::{
    Answer, Claim, ClaimState, EndCause, Outcome, ReleaseRefused, RequestKey, Sent, Slot,
};
use kelva_points::sample::Value;
use proptest::prelude::*;
use proptest::test_runner::{RngSeed, TestRunner};
use tokio::task::JoinHandle;

use self::events::any_event;
pub use self::events::{Answers, Ask, Event, Restart};
use crate::closed_handles::Part;
use crate::log::Log;
use crate::support::{
    FAN, MINUTE, Node, SECOND, SETPOINT, Site, end_the_wait, fan, in_run, lasting, setpoint,
    waited_for,
};
use crate::wire::{Fate, INSTANCE, LONGEST_WAIT, READ_COUNTS_FOR, Writers};

/// What the node has answered.
enum Told {
    /// With the start of the part that asked.
    Write(usize, Answer),
    Release(Result<Claim, ReleaseRefused>),
}

/// The building and what was asked of its node.
struct World {
    site: Site,
    node: Option<Node>,
    /// `None` while no node runs.
    part: Option<Part>,
    boots: u32,
    /// What is known of the clock in this boot.
    trust: SimulatedTrust,
    /// When the node was started last.
    began: MonotonicTime,
    requests: Vec<(Ask, u16)>,
    /// What was asked of the node and not answered yet. Each answer comes with its number in the order in which
    /// they come.
    calls: Vec<JoinHandle<(usize, Told)>>,
    answers: Arc<AtomicUsize>,
    /// Every claim that the node has ever told of, with its end when that came.
    told: BTreeMap<String, Claim>,
    /// The claims that a person has ended, as the node has told that person.
    ended: BTreeSet<String>,
    /// The claims that are not open, as the node that runs now has told.
    gone: BTreeSet<String>,
    answer: Answers,
    /// The device that is not at the address now, and whether the right one is.
    other: Option<(Arc<SimulatedDevice>, Writers)>,
    is_right: bool,
    has_disk: bool,
    /// The values that somebody else wrote to the slots of the configured device, and when.
    foreign: Vec<(ObjectIdentifier, PropertyValue, MonotonicTime)>,
    log: Log,
    /// How often the node has lost its power.
    crashes: usize,
}

impl World {
    async fn new() -> Self {
        let log = Log::new();
        let site = Site::new().await;
        // So the first claims have an end in civil time.
        let trust = SimulatedTrust::trusted();
        let node = site.start_node(in_run("boot-0", &trust)).await;
        Self {
            log,
            crashes: 0,
            began: site.now(),
            site,
            part: Some(Part::start(&node)),
            node: Some(node),
            boots: 0,
            trust,
            requests: Vec::new(),
            calls: Vec::new(),
            answers: Arc::default(),
            told: BTreeMap::new(),
            ended: BTreeSet::new(),
            gone: BTreeSet::new(),
            answer: Answers::Promptly,
            other: None,
            is_right: true,
            has_disk: true,
            foreign: Vec::new(),
        }
    }

    fn node(&self) -> &Node {
        self.node.as_ref().unwrap()
    }

    fn ask(&mut self, number: usize) {
        let (ask, lasts) = self.requests[number];
        let length = Duration::from_secs(lasts.into());
        let request = lasting(length, ask.request(number));
        let part = self.part.as_ref().unwrap();
        let (answer, start) = (part.commands.write(request), part.number);
        self.call(async move { Told::Write(start, answer.await) });
    }

    fn release(&mut self, claim: &Claim) {
        let answer = self.node().release(claim.id);
        self.call(async move { Told::Release(answer.await) });
    }

    fn call(&mut self, call: impl Future<Output = Told> + Send + 'static) {
        let answers = Arc::clone(&self.answers);
        self.calls.push(tokio::spawn(async move {
            let told = call.await;
            (answers.fetch_add(1, Ordering::Relaxed), told)
        }));
    }

    /// Releases the claim of the request with this number as soon as there is one, however the write goes.
    async fn release_at_once(&mut self, number: usize) {
        let key = RequestKey::new(&format!("key-{number}")).ok();
        for _ in 0..100 {
            let open = self.node().commands.open_claims();
            if let Some(claim) = open.iter().find(|claim| claim.key == key) {
                return self.release(claim);
            }
            self.site.pass(SECOND / 20).await;
        }
    }

    async fn happen(&mut self, event: Event) {
        match event {
            Event::Write { ask, lasts } => {
                self.requests.push((ask, lasts));
                self.ask(self.requests.len() - 1);
            }
            Event::Renew { lasts, is_released } => {
                if let Some((ask, _)) = self.requests.last().copied() {
                    let number = self.requests.len();
                    self.requests.push((ask, lasts));
                    self.ask(number);
                    if is_released {
                        self.release_at_once(number).await;
                    }
                }
            }
            Event::Again(number) => {
                if !self.requests.is_empty() {
                    self.ask(usize::from(number) % self.requests.len());
                }
            }
            Event::Release(number) => {
                let number = usize::from(number) % self.told.len().max(1);
                if let Some(claim) = self.told.values().nth(number).cloned() {
                    self.release(&claim);
                }
            }
            Event::ReleaseAll(times) => {
                let open = self.node().commands.open_claims().into_iter();
                let last = self.told.values().next_back().cloned();
                let claims: Vec<_> = open.chain(last).collect();
                for _ in 0..times {
                    for claim in &claims {
                        self.release(claim);
                    }
                }
            }
            Event::Pass(time) => self.site.pass(time).await,
            Event::Writes(values, releases) => self.site.wire.fates_are(values, releases),
            Event::Rounds(rounds) => self.site.wire.round_to(rounds.then_some(5.0)),
            Event::Device(answers) => {
                self.answer = answers;
                self.set_answers();
            }
            Event::Foreign(ask) => {
                if self.is_right {
                    let written = (ask.point().object(), ask.value(), self.site.now());
                    self.foreign.push(written);
                }
                self.site.foreign_write(ask.point(), 8, ask.value()).await;
            }
            Event::Emptied(point) => {
                let nothing = PropertyValue::Null;
                self.site.foreign_write(point, 8, nothing).await;
            }
            Event::Stronger(is_used) => {
                let value = if is_used {
                    PropertyValue::Real(15.0)
                } else {
                    PropertyValue::Null
                };
                self.site.foreign_write(SETPOINT, 5, value).await;
            }
            Event::Exchange { is_right, forgets } => self.exchange(is_right, forgets).await,
            Event::Disk(works) => self.set_disk(works).await,
            Event::TimeLost(seconds) => {
                let commands = self.node().commands.clone();
                let length = Duration::from_secs(seconds.into());
                tokio::spawn(async move { commands.time_was_lost(length).await });
            }
            Event::Crash {
                halt,
                restart,
                seconds,
            } => {
                if let Some(halt) = halt {
                    self.node().halt(halt);
                    self.site.pass(5 * SECOND).await;
                }
                self.part = None;
                self.node.take().unwrap().crash(&self.site).await;
                self.crashes += 1;
                self.calls.clear();
                // What was only in its memory is gone with it, such as an end that the disk did not take.
                self.told.retain(|_, claim| claim.is_recorded);
                self.gone.clear();
                self.set_disk(true).await;
                self.site.pass(Duration::from_secs(seconds.into())).await;
                let trust = match restart {
                    Restart::Process => None,
                    Restart::Machine { is_trusted: true } => Some(SimulatedTrust::trusted()),
                    Restart::Machine { is_trusted: false } => Some(SimulatedTrust::untrusted()),
                    Restart::MachineWaits => Some(waited_for()),
                };
                if let Some(trust) = trust {
                    self.boots += 1;
                    self.trust = trust;
                }
                self.began = self.site.now();
                let boot = in_run(&self.boot(), &self.trust);
                let node = self.site.start_node(boot).await;
                self.part = Some(Part::start(&node));
                self.node = Some(node);
            }
            Event::WaitEnds { is_trusted } => {
                if self.is_waiting() {
                    end_the_wait(&self.trust, is_trusted);
                }
            }
            Event::WaitHangs => {
                if self.is_waiting() {
                    // A minute more, so that a claim that is left then is late.
                    self.site.pass(LONGEST_WAIT + MINUTE).await;
                }
            }
            Event::PartEnds => {
                self.part.as_mut().unwrap().end(self.site.now());
                self.start_the_part();
            }
        }
    }

    /// The run of the boot clock in which the node is.
    fn boot(&self) -> String {
        format!("boot-{}", self.boots)
    }

    /// Whether the end of `claim` belongs to the run of the boot clock in which the node is.
    fn is_of_this_run(&self, claim: &Claim) -> bool {
        claim.hold.as_ref().unwrap().boot.as_str() == self.boot()
    }

    /// Whether the node waits for its clock.
    fn is_waiting(&self) -> bool {
        self.trust.trust().now().wait == BootWait::Waiting
    }

    fn set_answers(&self) {
        let device = &self.site.device;
        device.answer_truly();
        match self.answer {
            Answers::Promptly => device.resume_answering(),
            Answers::Slowly => {
                device.resume_answering();
                device.answer_after(Duration::from_millis(400));
            }
            Answers::Never => device.lose_answers(),
            Answers::Silent => device.stop_answering(),
        }
    }

    /// It cannot be started while the disk is away.
    fn start_the_part(&mut self) {
        if let Some(node) = &self.node
            && self.has_disk
            && let Some(part) = &mut self.part
            && part.is_over()
        {
            part.start_again(node);
        }
    }

    async fn exchange(&mut self, is_right: bool, forgets: bool) {
        if is_right == self.is_right {
            return;
        }
        self.is_right = is_right;
        // The one that goes has done what it was asked to do by then.
        self.site.pass(SECOND).await;
        let instance = if is_right { INSTANCE } else { INSTANCE + 1 };
        // Nobody asks it before it holds what it has to.
        self.site.wire.is_cut(true);
        let before = self.site.exchange(instance).await;
        if is_right && !forgets {
            // The right one keeps its slots while it is away.
            let (was, writers) = self.other.take().unwrap();
            for point in [SETPOINT, FAN] {
                for (slot, value) in (1..).zip(was.priority_array(point).await.unwrap()) {
                    if value != PropertyValue::Null {
                        self.site.foreign_write(point, slot, value).await;
                    }
                }
            }
            self.site.wire.restored(&writers);
        }
        self.site.wire.is_cut(false);
        self.other = Some(before);
        self.set_answers();
    }

    async fn set_disk(&mut self, works: bool) {
        if works == self.has_disk {
            return;
        }
        self.has_disk = works;
        if works {
            self.site.bring_file_back(self.node.as_ref()).await;
            self.start_the_part();
        } else {
            self.site.take_file_away();
        }
    }

    /// What the node says, what its ledger says and what it has sent are the same, or the node says that
    /// they are not.
    async fn check(&mut self) {
        self.site.wire.check();
        // What was answered is older than what is open now.
        let mut answers = finished(&mut self.calls).await;
        answers.sort_by_key(|(number, _)| *number);
        let (open, on_disk) = self.open().await;
        for (_, answer) in answers {
            self.take_answer(answer);
        }
        for claim in open.iter().cloned() {
            // One of this run ends in time, whatever else goes on: when the call to a device that is under way is over. And
            // it is decided of each other one when it ends, whether anybody knows the clock or not.
            let ends = if self.is_of_this_run(&claim) {
                claim.hold.as_ref().unwrap().ends
            } else {
                self.began.saturating_add(LONGEST_WAIT)
            };
            let is_late = ends.saturating_add(MINUTE / 2) <= self.site.now();
            assert!(!(claim.ending.is_none() && is_late), "{claim:?}");
            self.take(claim);
        }

        let is_open = |id: &str| open.iter().any(|claim| claim.id.to_string() == id);
        for id in on_disk.iter().filter(|id| !is_open(id)) {
            // It is being stored for somebody who still waits, or the node knows that it is over.
            let is_under_way = !self.calls.is_empty();
            if !is_under_way {
                let known = self.site.look_up(self.node(), id.parse().unwrap()).await;
                assert!(!known.is_open(), "{known:?}");
            }
        }
        for point in [SETPOINT, FAN] {
            self.check_slot(point).await;
        }
    }

    fn take_answer(&mut self, answer: Told) {
        let claim = match answer {
            Told::Write(start, answer) => {
                self.part.as_ref().unwrap().check(start, &answer);
                let Some(claim) = answer.claim else {
                    return;
                };
                assert_eq!(answer.outcome, claim.outcome);
                assert_eq!(answer.sent, claim.write.sent);
                claim
            }
            Told::Release(answer) => {
                let claim = match answer {
                    Ok(claim) => claim,
                    Err(ReleaseRefused::NotOpen(claim)) => {
                        self.gone.insert(claim.to_string());
                        return;
                    }
                    Err(_) => return,
                };
                let is_in_force = !matches!(
                    claim.state,
                    ClaimState::Ending { .. } | ClaimState::Over(_) | ClaimState::Refused
                );
                assert!(!is_in_force, "it was released: {claim:?}");
                if claim.is_recorded {
                    self.ended.insert(claim.id.to_string());
                }
                claim
            }
        };
        self.take(claim);
    }

    /// A value that the node wrote is in the slot only while a claim on the point is open.
    async fn check_slot(&self, point: Simulated) {
        let mut tries = 0;
        while let Some((held, claim)) = self.held(point).await
            && let Some(claim) = claim
            && self.claim_on(point).is_none()
            && !self.has_a_double(&claim)
            && !self.nobody_could_tell(&claim, &held).await
        {
            // The claim may have come or gone between the two questions.
            tries += 1;
            let rows = self.site.rows();
            assert!(tries < 3, "{claim} has left {held:?} behind: {rows:?}");
            self.site.pass(SECOND / 20).await;
        }
    }

    /// What the node's slot of `point` holds, and the claim that wrote it, unless somebody else did.
    async fn held(&self, point: Simulated) -> Option<(PropertyValue, Option<String>)> {
        let slots = self.site.slots(point).await;
        let (_, held) = slots.into_iter().find(|(slot, _)| *slot == 8)?;
        let claim = self.site.wire.claim_behind(point.object(), &held);
        Some((held, claim))
    }

    /// The claim that is open on `point`.
    fn claim_on(&self, point: Simulated) -> Option<Claim> {
        let id = if point == FAN {
            fan().id
        } else {
            setpoint().id
        };
        let open = self.node().commands.open_claims().into_iter();
        open.into_iter().find(|claim| claim.point == id)
    }

    /// Whether somebody else wrote the value of `claim` too, after the driver had read the slot for that write.
    /// `claim` wrote what is in the slot now, so its write has landed later than that. The value of the other
    /// one may have passed for it until then, and nobody can tell that it did.
    fn has_a_double(&self, claim: &str) -> bool {
        let written = self.site.wire.written();
        let mut writes = written
            .iter()
            .filter(|one| one.value != PropertyValue::Null);
        let write = writes.find(|one| one.claim.as_deref() == Some(claim));
        write.is_some_and(|write| {
            let mut foreign = self.foreign.iter();
            foreign.any(|(object, value, at)| {
                let is_same = *object == write.object && *value == write.value;
                is_same && at.saturating_add(READ_COUNTS_FOR) >= write.at
            })
        })
    }

    /// Whether `claim` wrote a number that the device changed to `held`, and no read told the node so in time.
    /// It is the one case in which the node leaves a value of its own: nobody can tell it from the number of
    /// somebody else.
    async fn nobody_could_tell(&self, claim: &str, held: &PropertyValue) -> bool {
        let claim = self.site.look_up(self.node(), claim.parse().unwrap()).await;
        let sent = &claim.hold.as_ref().unwrap().sent;
        let was_seen = matches!(claim.outcome, Outcome::Applied | Outcome::Shadowed { .. });
        let number = match held {
            PropertyValue::Real(number) => f64::from(*number),
            _ => return false,
        };
        let held = Value::Number(number);
        *sent != held
            && !self.node().was_told(&claim.id.to_string(), number)
            && claim.state == ClaimState::Over(EndCause::ReplacedByAnotherWriter)
            && !(was_seen && claim.write.after == Some(Slot::Holds(held)))
    }

    /// The claims that are open as the node says, and those that are open on its disk. They are the same, unless
    /// the node says that it is not recorded.
    async fn open(&self) -> (Vec<Claim>, BTreeSet<String>) {
        let mut tries = 0;
        loop {
            let open = self.node().commands.open_claims();
            let points: BTreeSet<_> = open.iter().map(|claim| claim.point).collect();
            assert_eq!(points.len(), open.len(), "{open:?}");
            let rows = self.site.rows().into_iter();
            let on_disk = rows.filter(|[_, state, _, _]| !["over", "refused"].contains(&&**state));
            let on_disk: BTreeSet<_> = on_disk.map(|[claim, _, _, _]| claim).collect();
            assert!(on_disk.len() <= 2, "{on_disk:?}");
            let is_there = |claim: &Claim| on_disk.contains(&claim.id.to_string());
            if open
                .iter()
                .all(|claim| !claim.is_recorded || is_there(claim))
            {
                return (open, on_disk);
            }
            // A change is on the disk a moment before the node hears that it is.
            tries += 1;
            assert!(tries < 3, "{open:?} {on_disk:?}");
            self.site.pass(SECOND / 20).await;
        }
    }

    /// Compares a claim with what was told of it before, and with what was sent for it.
    fn take(&mut self, claim: Claim) {
        let id = claim.id.to_string();
        assert!(!(claim.is_open() && self.gone.contains(&id)), "{claim:?}");
        if self.ended.contains(&id) {
            let is_in_force = claim.is_open() && !matches!(claim.state, ClaimState::Ending { .. });
            assert!(!is_in_force, "somebody has ended it: {claim:?}");
        }
        let sent = self.site.wire.written();
        let mut writes = sent
            .iter()
            .filter(|one| one.claim.as_ref() == Some(&id) && one.value != PropertyValue::Null);
        let write = writes.next();
        assert_eq!(writes.next(), None, "{id} was sent twice");
        match claim.write.sent {
            Sent::No => assert_eq!(write, None, "{claim:?}"),
            Sent::Yes => assert!(write.is_some(), "{claim:?}"),
            Sent::Unknown => {}
        }
        match claim.outcome {
            // The value was read in the slot, so it got there, or somebody else wrote the same.
            Outcome::Applied | Outcome::Shadowed { .. } => {
                assert!(claim.write.after.is_some(), "{claim:?}");
            }
            Outcome::Refused(_) => assert_eq!(claim.write.sent, Sent::No),
            Outcome::Failed(_) => assert_ne!(claim.write.sent, Sent::No),
            Outcome::Unknown => assert!(claim.is_open()),
        }
        // An end is under way exactly while there is one, and never for longer than went by since it was decided.
        // Both clocks go on together here.
        assert_eq!(
            claim.ending.is_some(),
            claim.under_way.is_some(),
            "{claim:?}"
        );
        if let (Some(ending), Some(under_way)) = (&claim.ending, &claim.under_way) {
            let since = self.site.date().duration_since(ending.at).unwrap();
            assert!(under_way.spent <= since, "{since:?} {claim:?}");
            assert!(under_way.seen <= self.site.now(), "{claim:?}");
        }
        if let (Some(hold), Some(ending)) = (&claim.hold, &claim.ending) {
            let (run, cause) = (hold.boot.as_str(), ending.cause.code());
            let is_too_early = self.site.wire.is_ended_too_early(&id, run, cause);
            assert!(!is_too_early, "the clock is not known: {claim:?}");
        }
        if let Some(before) = self.told.get(&id) {
            // Both clocks go on together here. So whichever of them decides, and however often, no claim gets more time
            // than it had at the beginning. Within one run it gets none at all: only the end in civil time knows nothing
            // of the time that was lost before.
            if let (Some(before), Some(now)) = (&before.hold, &claim.hold) {
                let given = claim.made.on_boot_clock.saturating_add(now.length);
                let is_same_run = before.boot == now.boot;
                let latest = if is_same_run { before.ends } else { given };
                let latest = latest.max(self.site.now());
                assert!(now.ends <= latest, "{before:?} {claim:?}");
            }
            // A claim that a later one took the place of can come back, when that one never landed.
            if before.outcome != Outcome::Unknown && !matches!(before.outcome, Outcome::Refused(_))
            {
                assert_eq!(before.outcome, claim.outcome, "{id}");
            }
            if before.ending.is_some() {
                assert_eq!(before.ending, claim.ending, "{id}");
            }
        }
        self.told.insert(id, claim);
    }

    /// Everything works again, and after a while nothing is in doubt any more.
    async fn settle(&mut self) {
        self.set_disk(true).await;
        self.site.wire.writes_are(Fate::Arrives);
        self.answer = Answers::Promptly;
        self.set_answers();
        self.exchange(true, false).await;
        if self.is_waiting() {
            end_the_wait(&self.trust, true);
        }
        // The path may have to finish a call to the device first.
        self.site.pass(10 * SECOND).await;
        for claim in self.node().commands.open_claims() {
            let is_decided = claim.ending.is_some() || self.is_of_this_run(&claim);
            assert!(is_decided, "nobody has decided it: {claim:?}");
        }
        // The driver leaves a device that is silent alone for a minute at most, and the node one that has
        // not done what it was to do.
        self.site.pass(80 * SECOND).await;
        self.check().await;
        assert!(self.calls.is_empty());
        // The end of one may have come at this very moment.
        if !self.node().commands.open_claims().iter().all(is_seen) {
            self.site.pass(3 * SECOND).await;
        }
        for claim in self.node().commands.open_claims() {
            assert!(claim.is_recorded, "{claim:?}");
            assert!(is_seen(&claim), "{claim:?}");
            let hold = claim.hold.as_ref().unwrap();
            // Its end may have come within the last second.
            let is_due = hold.ends.saturating_add(2 * SECOND) <= self.site.now();
            assert!(!is_due, "{claim:?}");
        }
        self.agree().await;

        // The longest write has two minutes.
        self.site.pass(2 * MINUTE).await;
        self.check().await;
        assert_eq!(self.node().commands.open_claims(), []);
        assert_eq!(self.node().commands.storage_error(), None);
        self.agree().await;
        for [claim, state, outcome, cause] in self.site.rows() {
            assert!(["over", "refused"].contains(&&*state), "{claim} {state}");
            assert_ne!(outcome, "unknown", "{claim}");
            self.the_log_tells(&claim, &state, &cause);
        }
    }

    /// Whoever reads only the log knows of `claim` that it began, and how it came to an end, once each. A crash may
    /// keep a line back, or have the node find out once more what it had not stored.
    fn the_log_tells(&self, claim: &str, state: &str, cause: &str) {
        let count = |words: &str, with: &str| {
            let lines = self.log.of(claim, words);
            lines.iter().filter(|line| line.contains(with)).count()
        };
        let may_be = |count: usize| (1..=1 + self.crashes).contains(&count);
        let accepted = count("a write is accepted", "");
        let refused = count("a write is refused", "");
        assert!(accepted <= 1, "{claim}");
        if state == "refused" {
            assert!(may_be(refused), "{claim}: {refused}");
            return;
        }
        // One is refused when nobody knows whether the disk has it, and a start that finds it there goes on with it.
        assert!((accepted, refused) == (1, 0) || self.crashes > 0, "{claim}");
        let why = format!(" cause=\"{cause}\"");
        let ended = count("a write has ended", &why);
        let failed = count("a write has failed", &why);
        if cause == "replaced" {
            // It may have been in force again in between.
            let again = count("a write is in force again", "");
            assert!(
                ended.abs_diff(1 + again) <= self.crashes,
                "{claim}: {ended} {again}"
            );
        } else {
            let last = if ended > 0 { ended } else { failed };
            assert!(may_be(last), "{claim} {cause}: {ended} {failed}");
        }
        // Nothing ends that was not to end, but by somebody else, by a loss or by a later claim.
        if ["released", "expired", "restarted"].contains(&cause) {
            assert!(may_be(count("a write is to end", &why)), "{claim} {cause}");
        }
    }

    /// The value in a slot is the one of its claim, or the node has none there. If it wrote that all the same,
    /// it lists the slot as one without a claim.
    async fn agree(&self) {
        for point in [SETPOINT, FAN] {
            let held = self.held(point).await;
            let orphans = self.node().commands.orphans().found;
            let id = if point == FAN {
                fan().id
            } else {
                setpoint().id
            };
            let is_listed = orphans.iter().any(|orphan| orphan.point == id);
            match (self.claim_on(point), held) {
                (Some(claim), held) => {
                    let sent = claim.hold.as_ref().map(|hold| hold.sent.clone());
                    let expected = format!("{sent:?} {:?}", claim.write.after);
                    let found = match held.unwrap().0 {
                        PropertyValue::Real(number) => format!("{:?}", f64::from(number)),
                        PropertyValue::Enumerated(state) => (state == 1).to_string(),
                        other => panic!("{other:?}"),
                    };
                    assert!(expected.contains(&found), "{found} {claim:?}");
                    assert!(!is_listed, "{orphans:?}");
                }
                // The node looks for what somebody else writes only where it has a claim, and at the start.
                (None, Some((held, Some(claim)))) if !self.has_a_double(&claim) => {
                    assert!(is_listed, "{claim} has left {held:?} behind in silence");
                }
                (None, _) => {}
            }
        }
    }
}

/// What has come of those of `calls` that are finished. The others stay.
async fn finished<T>(calls: &mut Vec<JoinHandle<T>>) -> Vec<T> {
    let mut results = Vec::new();
    let mut waiting = Vec::new();
    for call in calls.drain(..) {
        if call.is_finished() {
            results.push(call.await.unwrap());
        } else {
            waiting.push(call);
        }
    }
    *calls = waiting;
    results
}

/// Whether the claim is in force and was seen in its slot.
const fn is_seen(claim: &Claim) -> bool {
    matches!(
        claim.state,
        ClaimState::Applied | ClaimState::Shadowed { .. }
    )
}

/// Lets `events` happen one after the other, with a check after each, and then everything works again.
pub async fn all_goes_well(events: Vec<Event>) {
    let mut world = World::new().await;
    for event in events {
        world.happen(event).await;
        world.check().await;
    }
    world.settle().await;
}

/// How many cases both tests try in all. The gate runs few, so that it stays fast. `PROPTEST_CASES` asks for more.
fn cases() -> u32 {
    let cases = std::env::var("PROPTEST_CASES").ok();
    cases.and_then(|cases| cases.parse().ok()).unwrap_or(64)
}

/// Tries so many orders, each of which goes well. When somebody has set the seed, the `others` are not the same ones again.
///
/// This is no `proptest!`, because that takes the number and the seed from the environment once more, for each test.
fn so_many_go_well(cases: u32, are_others: bool) {
    let mut config = ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    if let (true, RngSeed::Fixed(seed)) = (are_others, &mut config.rng_seed) {
        *seed = !*seed;
    }
    // As many steps to a small case as all the cases together would have, unless somebody has set another number.
    if config.max_shrink_iters == u32::MAX {
        config.max_shrink_iters = self::cases().saturating_mul(4);
    }
    let any_events = proptest::collection::vec(any_event(), 1..25);
    let run = TestRunner::new(config).run(&any_events, |events| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        runtime.block_on(all_goes_well(events));
        Ok(())
    });
    run.unwrap_or_else(|failed| panic!("{failed}"));
}

#[test]
fn no_order_of_events_breaks_a_rule() {
    so_many_go_well(cases().div_ceil(2), false);
}

#[test]
fn no_other_order_of_events_breaks_a_rule() {
    so_many_go_well(cases() / 2, true);
}
