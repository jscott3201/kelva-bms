//! Whatever happens in whatever order: requests, releases, requests that are lost or late, lost answers,
//! silence, an exchange of the device, a device that rounds or is slow to show what it took, other writers,
//! a disk that fails, lost time, crashes and restarts. On two points of one device.
//!
//! The [wire](crate::wire) checks every request that writes when it leaves the node, and it knows who wrote
//! what a slot holds, which the node cannot. After each event the node is asked what it knows, and that is
//! compared with the ledger, with the requests and with the slots: **a value that the node wrote is in a slot
//! only while a claim of the node on that point is open.** At the end everything works again, and nothing may
//! be left of what was in doubt.
//!
//! An order that broke something once is a test of its own in [`known_orders`](crate::known_orders).
//!
//! More cases than the gate runs, and the same ones again:
//! `PROPTEST_CASES=20000 PROPTEST_RNG_SEED=1 cargo test -p kelva-points --test command any_order`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_base::clock::MonotonicTime;
use kelva_bench_device::{Point as Simulated, SimulatedDevice};
use kelva_points::command::{
    Answer, Claim, ClaimState, EndCause, Outcome, ReleaseRefused, RequestKey, Sent, Slot,
    WriteRequest,
};
use kelva_points::sample::Value;
use proptest::prelude::*;
use tokio::task::JoinHandle;

use crate::closed_handles::Part;
use crate::log::Log;
use crate::support::{
    FAN, Halt, MINUTE, Node, SECOND, SETPOINT, Site, boot, fan, lasting, set, setpoint, turn,
};
use crate::wire::{Fate, IN_FLIGHT, INSTANCE, READ_COUNTS_FOR, Writers};

/// The degrees that the node is asked for.
const DEGREES: [u8; 3] = [18, 21, 24];

/// What somebody wants, or writes to the node's slot without it.
#[derive(Clone, Copy, Debug)]
pub enum Ask {
    Degrees(u8),
    Fan(bool),
}

impl Ask {
    fn request(self, number: usize) -> WriteRequest {
        let key = format!("key-{number}");
        match self {
            Self::Degrees(degrees) => set(&key, degrees.into()),
            Self::Fan(on) => turn(&key, on),
        }
    }

    const fn point(self) -> Simulated {
        match self {
            Self::Degrees(_) => SETPOINT,
            Self::Fan(_) => FAN,
        }
    }

    fn value(self) -> PropertyValue {
        match self {
            Self::Degrees(degrees) => PropertyValue::Real(degrees.into()),
            Self::Fan(on) => PropertyValue::Enumerated(on.into()),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Asks for this for so many seconds, and does not wait for the answer.
    Write { ask: Ask, lasts: u16 },
    /// Asks for what was asked for last once more, with another end. It may be released as soon as the node
    /// has a claim for it.
    Renew { lasts: u16, is_released: bool },
    /// Asks for the same as the request with this number again, with the same key.
    Again(u8),
    /// Releases one of the claims that were made.
    Release(u8),
    /// Releases every claim that is open, so many times, and the one that was made last.
    ReleaseAll(u8),
    /// Lets time pass.
    Pass(Duration),
    /// What becomes of the requests that write a value from now on, and of those that release.
    Writes(Fate, Fate),
    /// The device makes a number out of each step of five degrees from now on, or takes them as they are.
    Rounds(bool),
    /// What the device does with requests from now on.
    Device(Answers),
    /// Somebody else writes this to the node's slot.
    Foreign(Ask),
    /// Somebody else empties the node's slot.
    Emptied(Simulated),
    /// Somebody else uses a stronger slot, or no longer.
    Stronger(bool),
    /// Another device is at the address, or the right one again. It may have forgotten its slots.
    Exchange { is_right: bool, forgets: bool },
    /// The file of the node is taken away, or put back.
    Disk(bool),
    /// So many seconds of the boot clock are confirmed as lost.
    TimeLost(u16),
    /// The part that asks for everything but releases ends or is given up, and is started again.
    PartEnds,
    /// The node stops at this point, loses its power, and starts again after some seconds.
    Crash {
        halt: Option<Halt>,
        is_same_boot: bool,
        seconds: u16,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Answers {
    Promptly,
    /// After 400 milliseconds, so that other things happen while a request is under way.
    Slowly,
    /// It carries requests out, and its answers get lost.
    Never,
    /// It takes no requests.
    Silent,
}

fn any_fate() -> impl Strategy<Value = Fate> {
    // At any moment for as long as the driver says that a request may be on its way.
    let after = || (0..60_u32).prop_map(|tenths| IN_FLIGHT * tenths / 60);
    prop_oneof![
        3 => Just(Fate::Arrives),
        2 => Just(Fate::Lost),
        2 => after().prop_map(Fate::Late),
        1 => after().prop_map(Fate::ShownLate),
        1 => Just(Fate::ReadBackLost),
    ]
}

fn any_event() -> impl Strategy<Value = Event> {
    let degrees = |degrees| proptest::sample::select(degrees).prop_map(Ask::Degrees);
    let ask = prop_oneof![
        3 => degrees(DEGREES.to_vec()),
        1 => any::<bool>().prop_map(Ask::Fan),
    ];
    // Now and then a value of the node.
    let foreign = degrees(vec![26, 27, 26, 27, 26, 27, 21]);
    let emptied = proptest::sample::select(vec![SETPOINT, SETPOINT, FAN]);
    let device = proptest::sample::select(vec![
        Answers::Promptly,
        Answers::Promptly,
        Answers::Slowly,
        Answers::Never,
        Answers::Silent,
    ]);
    let halt = proptest::option::of(proptest::sample::select(vec![
        Halt::BeforeWrite,
        Halt::AfterWrite,
        Halt::BeforeRelease,
        Halt::AfterRelease,
    ]));
    let time = prop_oneof![
        (0..80_u64).prop_map(|tenths| Duration::from_millis(100 * tenths)),
        (3..90_u64).prop_map(Duration::from_secs),
    ];
    prop_oneof![
        6 => (ask, 5..120_u16).prop_map(|(ask, lasts)| Event::Write { ask, lasts }),
        2 => (5..120_u16, any::<bool>())
            .prop_map(|(lasts, is_released)| Event::Renew { lasts, is_released }),
        1 => any::<u8>().prop_map(Event::Again),
        3 => any::<u8>().prop_map(Event::Release),
        2 => (1..4_u8).prop_map(Event::ReleaseAll),
        6 => time.prop_map(Event::Pass),
        4 => (any_fate(), any_fate())
            .prop_map(|(values, releases)| Event::Writes(values, releases)),
        1 => any::<bool>().prop_map(Event::Rounds),
        3 => device.prop_map(Event::Device),
        2 => foreign.prop_map(Event::Foreign),
        1 => emptied.prop_map(Event::Emptied),
        1 => any::<bool>().prop_map(Event::Stronger),
        2 => (any::<bool>(), any::<bool>())
            .prop_map(|(is_right, forgets)| Event::Exchange { is_right, forgets }),
        1 => any::<bool>().prop_map(Event::Disk),
        1 => (0..60_u16).prop_map(Event::TimeLost),
        1 => Just(Event::PartEnds),
        2 => (halt, any::<bool>(), 0..60_u16).prop_map(|(halt, is_same_boot, seconds)| {
            Event::Crash { halt, is_same_boot, seconds }
        }),
    ]
}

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
    part: Part,
    boots: u32,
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
        let (site, node) = Site::with_node().await;
        Self {
            log,
            crashes: 0,
            site,
            part: Part::start(&node),
            node: Some(node),
            boots: 0,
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
        let answer = self.part.commands.write(request);
        let start = self.part.number;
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
                is_same_boot,
                seconds,
            } => {
                if let Some(halt) = halt {
                    self.node().halt(halt);
                    self.site.pass(5 * SECOND).await;
                }
                self.node.take().unwrap().crash(&self.site).await;
                self.crashes += 1;
                self.calls.clear();
                // What was only in its memory is gone with it, such as an end that the disk did not take.
                self.told.retain(|_, claim| claim.is_recorded);
                self.gone.clear();
                self.set_disk(true).await;
                self.site.pass(Duration::from_secs(seconds.into())).await;
                self.boots += u32::from(!is_same_boot);
                let boot = boot(&format!("boot-{}", self.boots), self.boots % 2 == 1);
                let node = self.site.start_node(boot).await;
                self.part = Part::start(&node);
                self.node = Some(node);
            }
            Event::PartEnds => {
                self.part.end(self.site.now());
                self.start_the_part();
            }
        }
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
            && self.part.is_over()
        {
            self.part.start_again(node);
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
                self.part.check(start, &answer);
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
        if let Some(before) = self.told.get(&id) {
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
        // The driver leaves a device that is silent alone for a minute at most, and the node one that has
        // not done what it was to do.
        self.site.pass(90 * SECOND).await;
        self.check().await;
        assert!(self.calls.is_empty());
        // The end of one may have come at this very moment.
        if !self.node().commands.open_claims().iter().all(is_seen) {
            self.site.pass(3 * SECOND).await;
        }
        for claim in self.node().commands.open_claims() {
            assert!(claim.is_recorded, "{claim:?}");
            assert!(is_seen(&claim), "{claim:?}");
            // Its end may have come within the last second.
            let ends = claim.hold.as_ref().unwrap().ends;
            let is_due = ends.saturating_add(2 * SECOND) <= self.site.now();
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

/// The gate runs few cases, so that it stays fast. `PROPTEST_CASES` asks for more.
fn cases() -> u32 {
    let cases = std::env::var("PROPTEST_CASES").ok();
    cases.and_then(|cases| cases.parse().ok()).unwrap_or(64)
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::with_cases(cases())
    })]

    #[test]
    fn no_order_of_events_breaks_a_rule(
        events in proptest::collection::vec(any_event(), 1..25),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        runtime.block_on(all_goes_well(events));
    }
}
