//! Whether each kind of work has its turn at the device: the first try for a release that somebody waits for, the
//! next try for another claim that is to end, and the read of a slot.
//!
//! The test device asks this at each call, in every test. It goes by the rule and by what the node shows to
//! everybody, and knows nothing of how the command path chooses. So a way to keep some work from the device for too
//! long fails the test in which it happens, also when that test is about something else.
//!
//! The command path alone knows when it wants to try again. Here a claim counts as due only when it has to be due by
//! then: its end was decided since the last call for its slot, or a device was lost since, or the longest wait
//! between two calls is over.
//!
//! A release whose claim is over needs nothing of the device: the node answers it before its next call there.
//! Whether it did cannot be known here until whoever asked has run, and that may be after the call has begun. So
//! such a release does not count as waiting at the first call that finds it here. It does from the second one on:
//! by then its answer is overdue. One whose claim is open counts at once, also while the write of that is under
//! way.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::MonotonicTime;
use kelva_base::id::{ClaimId, PointId};
use kelva_points::command::{Claim, ClaimState, Commands, EndCause};

/// For how many turns of the two other kinds a kind waits at most.
const MOST_TURNS: u32 = 2;

/// A claim is due again by then when its device can be asked, and a second more for what is between two calls.
const DUE_AGAIN: Duration = Duration::from_secs(60 + 1);

/// The same for a claim that is to end, while its device counts as lost.
const DUE_AGAIN_WHILE_LOST: Duration = Duration::from_secs(5 * 60 + 1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    First,
    End,
    Read,
}

/// What may be asked of the device for a slot.
#[derive(Clone, Copy, Debug)]
pub struct May {
    pub release: bool,
    pub look: bool,
}

/// What one node asks of the device, and what waits meanwhile.
#[derive(Clone, Default)]
pub struct Turns(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    /// What the node shows. `None` before it runs and when nobody is to ask for anything any more.
    commands: Option<Commands>,
    /// The points that the node may write.
    points: BTreeSet<PointId>,
    /// When the last call for a slot came to its end, by place. It is not here when the claim there is due.
    asked: BTreeMap<String, MonotonicTime>,
    /// The open claims that were seen, and whether each was to end.
    seen: BTreeMap<ClaimId, bool>,
    releases: Vec<Release>,
    /// The claims whose release was answered. Nobody waits for their next try.
    answered: BTreeSet<ClaimId>,
    write: Write,
    /// The kind that had the last turn, if that is known.
    last: Option<Kind>,
    /// For how many turns in a row each kind has had something to do and no turn.
    kinds: BTreeMap<Kind, u32>,
    /// The same for each claim that is due.
    claims: BTreeMap<ClaimId, (Kind, u32)>,
}

/// A release that somebody waits for.
struct Release {
    claim: ClaimId,
    is_over: Arc<AtomicBool>,
    /// Whether it was here at the last call already.
    is_seen: bool,
    turns: u32,
}

/// The write that is being carried out. It may ask for the slot of its own point before, and that is no turn.
#[derive(Default)]
enum Write {
    #[default]
    None,
    Begins(PointId),
    MayAsk(PointId),
}

/// Somebody waits for a release until this is dropped.
pub struct Asked {
    turns: Turns,
    claim: ClaimId,
    is_over: Arc<AtomicBool>,
}

impl Asked {
    /// The node has answered.
    pub fn answer_came(self) {
        self.turns.state().answered.insert(self.claim);
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
    }
}

impl Turns {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    /// The node with these `commands` runs from now on, and may write `points`.
    pub fn node_runs(&self, commands: Commands, points: BTreeSet<PointId>) {
        let mut state = self.state();
        state.commands = Some(commands);
        state.points = points;
    }

    /// From now on nobody can ask the node for anything, and nothing is looked at here.
    pub fn nobody_asks(&self) {
        self.state().commands = None;
    }

    pub fn release_is_asked(&self, claim: ClaimId) -> Asked {
        let is_over = Arc::new(AtomicBool::new(false));
        self.state().releases.push(Release {
            claim,
            is_over: Arc::clone(&is_over),
            is_seen: false,
            turns: 0,
        });
        Asked {
            turns: self.clone(),
            claim,
            is_over,
        }
    }

    /// The driver has lost a device since the node asked for that, so every slot is due.
    pub fn device_was_lost(&self) {
        self.state().asked.clear();
    }

    pub fn write_begins(&self, point: PointId) {
        self.state().write = Write::Begins(point);
    }

    /// The node has asked whether it may write.
    pub fn may_write(&self, may: bool) {
        let mut state = self.state();
        if let Write::Begins(point) = state.write {
            state.write = if may {
                Write::MayAsk(point)
            } else {
                Write::None
            };
        }
    }

    /// The value of a write goes out now.
    pub fn write_goes_out(&self) {
        self.state().write = Write::None;
    }

    /// A call for the slot at `place` has come to its end.
    pub fn ends(&self, place: &str, now: MonotonicTime) {
        self.state().asked.insert(place.to_owned(), now);
    }

    /// A call for the slot at `place` begins: a try to release the claim `released`, or a read. Gives who had to
    /// wait for too long.
    pub fn begins(
        &self,
        place: &str,
        released: Option<ClaimId>,
        now: MonotonicTime,
        may: impl Fn(&str) -> May,
    ) -> Vec<String> {
        let mut state = self.state();
        let Some(commands) = &state.commands else {
            return Vec::new();
        };
        let open = commands.open_claims();
        state.begins(place, released, now, &open, may)
    }
}

impl State {
    fn begins(
        &mut self,
        place: &str,
        released: Option<ClaimId>,
        now: MonotonicTime,
        open: &[Claim],
        may: impl Fn(&str) -> May,
    ) -> Vec<String> {
        let all_open: BTreeSet<_> = open.iter().map(|claim| claim.id).collect();
        let open = open.iter().filter_map(|claim| {
            let hold = claim.hold.as_ref()?;
            (claim.state != ClaimState::Pending).then_some((claim, hold.place.as_str()))
        });
        let open: Vec<_> = open.collect();
        for (claim, at) in &open {
            let is_to_end = claim.ending.is_some();
            if self.seen.insert(claim.id, is_to_end) == Some(false) && is_to_end {
                self.asked.remove(*at);
            }
        }
        let is_of_a_write = match std::mem::take(&mut self.write) {
            Write::MayAsk(point) => open
                .iter()
                .any(|(claim, at)| claim.point == point && *at == place),
            Write::None | Write::Begins(_) => false,
        };
        self.releases
            .retain(|release| !release.is_over.load(Ordering::Relaxed));
        let had = self.kind_of(released, &open);
        let waited: Vec<_> = self.kinds.keys().copied().collect();
        // A call that belongs to a write keeps nobody waiting.
        let turn = u32::from(!is_of_a_write);

        let mut wrong = self.claims_wait(place, turn, now, &open, may);
        self.releases_wait(released, turn, &all_open);
        // It may have been the turn of one that is to end.
        let maybe = had.unwrap_or(Kind::End);
        self.kinds.retain(|kind, _| *kind != maybe);
        for (kind, turns) in &self.kinds {
            if *turns > MOST_TURNS {
                wrong.push(format!(
                    "{kind:?} has something to do and waits for {turns} turns"
                ));
            }
            // Whoever had the last turn is at the back.
            if let Some(had) = had
                && turn > 0
                && self.last == Some(had)
                && waited.contains(kind)
            {
                wrong.push(format!(
                    "{had:?} has two turns in a row, and {kind:?} waits"
                ));
            }
        }
        if turn > 0 {
            self.last = had;
        }
        wrong
    }

    /// Whose turn it is when the claim `released` is tried, or a slot is read. `None` when nobody can tell: the
    /// caller of a release may be gone before the first try.
    fn kind_of(&self, released: Option<ClaimId>, open: &[(&Claim, &str)]) -> Option<Kind> {
        let Some(released) = released else {
            return Some(Kind::Read);
        };
        if self
            .releases
            .iter()
            .any(|release| release.claim == released)
        {
            return Some(Kind::First);
        }
        let claim = open.iter().find(|(claim, _)| claim.id == released);
        let may_be_first = claim.is_none_or(|(claim, _)| {
            let cause = claim.ending.as_ref().map(|ending| ending.cause);
            claim.release_tries <= 1 && cause == Some(EndCause::Released)
        });
        let is_to_end = !may_be_first || self.answered.contains(&released);
        is_to_end.then_some(Kind::End)
    }

    /// Counts a `turn` for every release that is not answered. One of a claim that is not among those that are
    /// `open` counts only if it was here at the last call too.
    fn releases_wait(&mut self, released: Option<ClaimId>, turn: u32, open: &BTreeSet<ClaimId>) {
        let mut longest = None;
        for release in &mut self.releases {
            let was_seen = std::mem::replace(&mut release.is_seen, true);
            if Some(release.claim) == released {
                release.turns = 0;
            } else if was_seen || open.contains(&release.claim) {
                release.turns += turn;
                longest = longest.max(Some(release.turns));
            }
        }
        match longest {
            Some(turns) => self.kinds.insert(Kind::First, turns),
            None => self.kinds.remove(&Kind::First),
        };
    }

    /// Counts a `turn` for every claim that is due beside the one at `place`, and for their kinds. Gives the claims
    /// that wait for too long.
    fn claims_wait(
        &mut self,
        place: &str,
        turn: u32,
        now: MonotonicTime,
        open: &[(&Claim, &str)],
        may: impl Fn(&str) -> May,
    ) -> Vec<String> {
        let points = open.iter().map(|(claim, _)| claim.point);
        let points: BTreeSet<_> = self.points.iter().copied().chain(points).collect();
        let most = 3 * u32::try_from(points.len()).unwrap();
        let mut wrong = Vec::new();
        let mut before = std::mem::take(&mut self.claims);
        for (claim, at) in open {
            let is_first = self.releases.iter().any(|one| one.claim == claim.id);
            if *at == place || is_first {
                continue;
            }
            let may = may(at);
            let (kind, may, again) = match (claim.ending.is_some(), may.look) {
                (true, true) => (Kind::End, may.release, DUE_AGAIN),
                (true, false) => (Kind::End, may.release, DUE_AGAIN_WHILE_LOST),
                (false, look) => (Kind::Read, may.release && look, DUE_AGAIN),
            };
            let asked = self.asked.get(*at);
            if !may || asked.is_some_and(|asked| now < asked.saturating_add(again)) {
                continue;
            }
            let before = before.remove(&claim.id).filter(|(was, _)| *was == kind);
            let turns = before.map_or(0, |(_, turns)| turns) + turn;
            if turns > most {
                let id = claim.id;
                wrong.push(format!(
                    "{id} is due ({kind:?}) and waits for {turns} turns"
                ));
            }
            self.claims.insert(claim.id, (kind, turns));
        }
        for kind in [Kind::End, Kind::Read] {
            if self.claims.values().any(|(of, _)| *of == kind) {
                *self.kinds.entry(kind).or_default() += turn;
            } else {
                self.kinds.remove(&kind);
            }
        }
        wrong
    }
}

/// The node never answers it, and reads one slot after the other.
#[test]
fn a_release_without_an_answer_is_seen_to_wait_also_when_its_claim_is_over() {
    let turns = Turns::default();
    let _asked = turns.release_is_asked(ClaimId::mint(UNIX_EPOCH, [1; 10]).unwrap());
    let now = MonotonicTime::from_origin(Duration::ZERO);
    let may = |_: &str| May {
        release: true,
        look: true,
    };
    let read = || turns.state().begins("a slot", None, now, &[], may);
    assert!(read().is_empty() && read().is_empty());
    assert_eq!(read(), ["Read has two turns in a row, and First waits"]);
}
