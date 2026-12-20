//! Whatever happens in whatever order: requests, releases, requests that are lost or late, lost answers,
//! silence, an exchange of the device, other writers, a disk that fails, lost time, crashes and restarts.
//!
//! The [wire](crate::wire) checks every request that writes when it leaves the node. After each event the
//! node is asked what it knows, and that is compared with the ledger and with the requests. At the end
//! everything works again, and nothing may be left of what was in doubt.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::SimulatedDevice;
use kelva_points::command::{Answer, Answered, Claim, ClaimState, Outcome, Sent};
use proptest::prelude::*;
use tokio::task::JoinHandle;

use crate::support::{Halt, MINUTE, Node, SECOND, SETPOINT, Site, boot, end_of, lasting, set};
use crate::wire::{Fate, INSTANCE};

#[derive(Clone, Debug)]
enum Event {
    /// Asks for these degrees for so many seconds, and does not wait for the answer.
    Write { degrees: u8, lasts: u16 },
    /// Asks for the same as the request with this number again.
    Again(u8),
    /// Releases one of the claims that were made.
    Release(u8),
    /// Lets seconds pass.
    Pass(u16),
    /// What becomes of the requests that write from now on.
    Writes(Fate),
    /// What the device does with requests from now on.
    Device(Answers),
    /// Somebody else writes this to the node's slot, or empties it.
    Foreign(Option<u8>),
    /// Somebody else uses a stronger slot, or no longer.
    Stronger(bool),
    /// Another device is at the address, or the right one again. It may have forgotten its slots.
    Exchange { is_right: bool, forgets: bool },
    /// The file of the node is taken away, or put back.
    Disk(bool),
    /// So many seconds of the boot clock are confirmed as lost.
    TimeLost(u16),
    /// The node stops at this point, loses its power, and starts again after some seconds.
    Crash {
        halt: Option<Halt>,
        is_same_boot: bool,
        seconds: u16,
    },
}

#[derive(Clone, Copy, Debug)]
enum Answers {
    Promptly,
    /// After 400 milliseconds, so that other things happen while a request is under way.
    Slowly,
    /// It carries requests out, and its answers get lost.
    Never,
    /// It takes no requests.
    Silent,
}

fn any_event() -> impl Strategy<Value = Event> {
    let degrees = || proptest::sample::select(vec![18, 21, 24]);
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
    // The node's own values too: nobody can tell then who wrote them.
    let foreign = proptest::sample::select(vec![None, Some(21), Some(26), Some(27)]);
    prop_oneof![
        6 => (degrees(), 5..120_u16).prop_map(|(degrees, lasts)| Event::Write { degrees, lasts }),
        1 => any::<u8>().prop_map(Event::Again),
        3 => any::<u8>().prop_map(Event::Release),
        6 => prop_oneof![0..3_u16, 3..90_u16].prop_map(Event::Pass),
        2 => proptest::sample::select(vec![Fate::Arrives, Fate::Lost, Fate::Late])
            .prop_map(Event::Writes),
        3 => device.prop_map(Event::Device),
        2 => foreign.prop_map(Event::Foreign),
        1 => any::<bool>().prop_map(Event::Stronger),
        2 => (any::<bool>(), any::<bool>())
            .prop_map(|(is_right, forgets)| Event::Exchange { is_right, forgets }),
        1 => any::<bool>().prop_map(Event::Disk),
        1 => (0..60_u16).prop_map(Event::TimeLost),
        2 => (halt, any::<bool>(), 0..60_u16).prop_map(|(halt, is_same_boot, seconds)| {
            Event::Crash { halt, is_same_boot, seconds }
        }),
    ]
}

/// The building and what was asked of its node.
struct World {
    site: Site,
    node: Option<Node>,
    boots: u32,
    requests: Vec<(u8, u16)>,
    answers: Vec<JoinHandle<Answer>>,
    /// Every claim that the node has ever told of, with its end when that came.
    told: BTreeMap<String, Claim>,
    answer: Answers,
    /// The device that is not at the address now, and whether the right one is.
    other: Option<Arc<SimulatedDevice>>,
    is_right: bool,
    has_disk: bool,
}

impl World {
    async fn new() -> Self {
        let (site, node) = Site::with_node().await;
        Self {
            site,
            node: Some(node),
            boots: 0,
            requests: Vec::new(),
            answers: Vec::new(),
            told: BTreeMap::new(),
            answer: Answers::Promptly,
            other: None,
            is_right: true,
            has_disk: true,
        }
    }

    fn node(&self) -> &Node {
        self.node.as_ref().unwrap()
    }

    fn ask(&mut self, number: usize) {
        let (degrees, lasts) = self.requests[number];
        let length = Duration::from_secs(lasts.into());
        let request = set(&format!("key-{number}"), degrees.into());
        let answer = self.node().commands.write(lasting(length, request));
        self.answers.push(tokio::spawn(answer));
    }

    async fn happen(&mut self, event: Event) {
        match event {
            Event::Write { degrees, lasts } => {
                self.requests.push((degrees, lasts));
                self.ask(self.requests.len() - 1);
            }
            Event::Again(number) => {
                if !self.requests.is_empty() {
                    self.ask(usize::from(number) % self.requests.len());
                }
            }
            Event::Release(number) => {
                let claims: Vec<_> = self.told.values().map(|claim| claim.id).collect();
                if !claims.is_empty() {
                    let claim = claims[usize::from(number) % claims.len()];
                    tokio::spawn(self.node().commands.release(end_of(claim)));
                }
            }
            Event::Pass(seconds) => {
                self.site.pass(Duration::from_secs(seconds.into())).await;
            }
            Event::Writes(fate) => self.site.wire.writes_are(fate),
            Event::Device(answers) => {
                self.answer = answers;
                self.set_answers();
            }
            Event::Foreign(degrees) => {
                let value = degrees.map_or(PropertyValue::Null, |degrees| {
                    PropertyValue::Real(degrees.into())
                });
                self.site.foreign_write(SETPOINT, 8, value).await;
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
                self.answers.clear();
                // What was only in its memory is gone with it, such as an end that the disk did not take.
                self.told.retain(|_, claim| claim.is_recorded);
                self.set_disk(true).await;
                self.site.pass(Duration::from_secs(seconds.into())).await;
                self.boots += u32::from(!is_same_boot);
                let boot = boot(&format!("boot-{}", self.boots), self.boots % 2 == 1);
                self.node = Some(self.site.start_node(boot).await);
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

    async fn exchange(&mut self, is_right: bool, forgets: bool) {
        if is_right == self.is_right {
            return;
        }
        self.is_right = is_right;
        let instance = if is_right { INSTANCE } else { INSTANCE + 1 };
        let before = self.site.exchange(instance).await;
        if is_right && !forgets {
            // The right one keeps its slots while it is away.
            let was = self.other.take().unwrap();
            for (slot, value) in (1..).zip(was.priority_array(SETPOINT).await.unwrap()) {
                if value != PropertyValue::Null {
                    self.site.foreign_write(SETPOINT, slot, value).await;
                }
            }
        }
        self.other = Some(before);
        self.set_answers();
    }

    async fn set_disk(&mut self, works: bool) {
        if works == self.has_disk {
            return;
        }
        self.has_disk = works;
        if works {
            self.site.bring_file_back().await;
        } else {
            self.site.take_file_away();
        }
    }

    /// What the node says, what its ledger says and what it has sent are the same, or the node says that
    /// they are not.
    async fn check(&mut self) {
        self.site.wire.check();
        let (open, on_disk) = self.open().await;
        let mut answers = Vec::new();
        let mut waiting = Vec::new();
        for answer in self.answers.drain(..) {
            if answer.is_finished() {
                answers.push(answer.await.unwrap());
            } else {
                waiting.push(answer);
            }
        }
        self.answers = waiting;
        let told = answers.into_iter().filter_map(|answer| {
            let claim = answer.claim?;
            assert_eq!(answer.outcome, claim.outcome);
            assert_eq!(answer.sent, claim.write.sent);
            Some(claim)
        });
        for claim in told.chain(open.iter().cloned()) {
            self.take(claim);
        }

        let is_open = |id: &str| open.iter().any(|claim| claim.id.to_string() == id);
        for id in on_disk.iter().filter(|id| !is_open(id)) {
            // It is being stored for somebody who still waits, or the node knows that it is over.
            let is_under_way = !self.answers.is_empty();
            if !is_under_way {
                let known = self.site.look_up(self.node(), id.parse().unwrap()).await;
                assert!(!known.is_open(), "{known:?}");
            }
        }
    }

    /// The claim that is open as the node says, and the one that is open on its disk. They are the same,
    /// unless the node says that it is not recorded.
    async fn open(&self) -> (Vec<Claim>, BTreeSet<String>) {
        let mut tries = 0;
        loop {
            let open = self.node().commands.open_claims();
            assert!(open.len() <= 1, "{open:?}");
            let rows = self.site.rows().into_iter();
            let on_disk = rows.filter(|[_, state, _, _]| !["over", "refused"].contains(&&**state));
            let on_disk: BTreeSet<_> = on_disk.map(|[claim, _, _, _]| claim).collect();
            assert!(on_disk.len() <= 1, "{on_disk:?}");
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
        // The driver leaves a device that is silent alone for a minute at most.
        self.site.pass(90 * SECOND).await;
        self.check().await;
        assert!(self.answers.is_empty());
        // The end of one may have come at this very moment.
        if !self.node().commands.open_claims().iter().all(is_seen) {
            self.site.pass(3 * SECOND).await;
        }
        let open = self.node().commands.open_claims();
        let held = self.site.held().await;
        let is_tried_later = open.iter().any(has_lost_its_release);
        for claim in &open {
            assert!(claim.is_recorded, "{claim:?}");
            if is_tried_later {
                continue;
            }
            assert!(is_seen(claim), "{claim:?}");
            // Its end may have come within the last second.
            let ends = claim.hold.as_ref().unwrap().ends;
            assert!(
                ends.saturating_add(2 * SECOND) > self.site.now(),
                "{claim:?}"
            );
        }
        if !is_tried_later {
            self.agree(&open, held).await;
        }

        // The longest write has two minutes, and a release is tried every five minutes at least.
        self.site.pass(2 * MINUTE).await;
        if is_tried_later {
            self.site.pass_quickly(4 * MINUTE).await;
        }
        self.check().await;
        assert_eq!(self.node().commands.open_claims(), []);
        assert_eq!(self.node().commands.storage_error(), None);
        let held = self.site.held().await;
        self.agree(&[], held).await;
        for [claim, state, outcome, _] in self.site.rows() {
            assert!(["over", "refused"].contains(&&*state), "{claim} {state}");
            assert_ne!(outcome, "unknown", "{claim}");
        }
    }

    /// A value in the slot is the one of the claim, or it is listed as one without a claim.
    async fn agree(&self, open: &[Claim], held: Option<f32>) {
        let orphans = self.node().commands.orphans();
        match (open, held) {
            ([claim], held) => {
                let found = held.map(|held| format!("{:?}", f64::from(held)));
                let expected = format!("{:?}", claim.write.after);
                assert!(expected.contains(&found.unwrap()), "{claim:?}");
                assert_eq!(orphans, []);
            }
            // The node looks for what somebody else writes only where it has a claim, and at the start.
            (_, Some(value)) => {
                let held = PropertyValue::Real(value);
                let wire = &self.site.wire;
                let is_foreign = wire.is_foreign(SETPOINT.object(), &held);
                assert!(is_foreign || orphans.len() == 1, "{held:?}");
            }
            (_, None) => {}
        }
    }
}

/// Whether the claim is in force and was seen in its slot.
const fn is_seen(claim: &Claim) -> bool {
    matches!(
        claim.state,
        ClaimState::Applied | ClaimState::Shadowed { .. }
    )
}

/// Whether the claim is to end, and the last request to empty its slot got lost. While the device answers to
/// everything else, nothing tells the node that the next one would arrive.
fn has_lost_its_release(claim: &Claim) -> bool {
    matches!(claim.state, ClaimState::Ending { .. })
        && claim.release.answer == Some(Answered::Nothing)
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(64) })]

    #[test]
    fn no_order_of_events_breaks_a_rule(
        events in proptest::collection::vec(any_event(), 1..25),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut world = World::new().await;
            for event in events {
                world.happen(event).await;
                world.check().await;
            }
            world.settle().await;
        });
    }
}
