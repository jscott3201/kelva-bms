//! That a trouble is told once when it begins and once when it is over, at the right look and with the right time.
//!
//! The cases are rows of [`cases`](crate::cases): a service looks at a thing, and stores what it was told. Times are seconds
//! since the case began.

use std::fmt::Debug;
use std::hash::Hash;
use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::cases::{Failure, Row, UnderTest, after, at_once, run};
use crate::clock::{BootId, Clock};

mod count;
mod histories;
mod plain;
mod table;
mod times;
mod walk;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const TEN_MINUTES: Duration = Duration::from_secs(600);
const HOUR: Duration = Duration::from_secs(3600);

/// The times that the health events of devices and networks have.
const DAMPING: Damping = Damping {
    hold_back: MINUTE,
    better_for: TEN_MINUTES,
};

/// A set of states that a test goes through.
trait Set: Ranked + Debug + Hash + 'static {
    /// Every one, the best first.
    const ALL: &'static [Self];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Device {
    Online,
    Slow,
    NotConfirmed,
    Changed,
    Moved,
    Offline,
    NoRoute,
    Replaced,
}
use Device::{Changed, Moved, NoRoute, NotConfirmed, Offline, Online, Replaced, Slow};

impl Ranked for Device {
    const BEST: Self = Online;
}

impl Set for Device {
    const ALL: &'static [Self] = &[
        Online,
        Slow,
        NotConfirmed,
        Changed,
        Moved,
        Offline,
        NoRoute,
        Replaced,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Network {
    Up,
    Degraded,
    Down,
}

impl Ranked for Network {
    const BEST: Self = Self::Up;
}

impl Set for Network {
    const ALL: &'static [Self] = &[Self::Up, Self::Degraded, Self::Down];
}

/// When every case begins.
fn noon() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// Whoever looks at a thing and stores what it was told.
struct Service<S> {
    rule: ToldState<S>,
    stored: Stored<S>,
    clock: Clock,
    calls: Vec<Moment>,
}

/// What it has on its disk, and the number that it counts from.
#[derive(Clone, Copy)]
struct Stored<S> {
    damping: Damping,
    told: S,
    count: u64,
}

/// What the thing does until a row changes it.
struct Thing<S> {
    state: Option<S>,
    changes: u64,
    call: Call,
    /// The next call has the time of the one that was so many calls before it, and not of now.
    calls_back: usize,
}

impl<S> Default for Thing<S> {
    fn default() -> Self {
        Self {
            state: None,
            changes: 0,
            call: Call::Look,
            calls_back: 0,
        }
    }
}

/// What the service does in a row. It looks, unless the row says something else.
#[derive(Default)]
enum Call {
    #[default]
    Look,
    End,
    Ask,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Says<S> {
    /// This state is told, with the second of its time and the number of changes.
    Tells(S, i64, u64),
    IsBetterSince(i64),
}
use Says::{IsBetterSince, Tells};

type Line<S> = Row<Thing<S>, Says<S>>;

impl<S: Set> UnderTest for Service<S> {
    type Stored = Stored<S>;
    type Inputs = Thing<S>;
    type Output = Says<S>;

    fn start(stored: Stored<S>, clock: Clock, _: BootId) -> Self {
        Self {
            rule: ToldState::new(stored.damping, stored.told, stored.count),
            stored,
            clock,
            calls: Vec::new(),
        }
    }

    fn stop(self) -> Stored<S> {
        self.stored
    }

    fn step(&mut self, thing: &mut Thing<S>) -> Option<Says<S>> {
        let second = |time: Moment| match time.civil().duration_since(noon()) {
            Ok(since) => i64::try_from(since.as_secs()).unwrap(),
            Err(before) => -i64::try_from(before.duration().as_secs()).unwrap(),
        };
        self.calls.push(self.clock.now());
        let back = mem::take(&mut thing.calls_back);
        let at = self.calls[self.calls.len() - 1 - back];
        let change = match mem::take(&mut thing.call) {
            Call::Look => self.rule.look(at, thing.state, thing.changes),
            Call::End => self.rule.end(at),
            Call::Ask => return Some(IsBetterSince(second(self.rule.better_since()?))),
        }?;
        // Both of its times are those of one call.
        assert!(self.calls.contains(&change.since), "{change:?}");
        assert_eq!(change.before, self.stored.told);
        assert_eq!(change.now, self.rule.told());
        self.stored.told = change.now;
        Some(Tells(change.now, second(change.since), change.changes))
    }
}

/// The thing is in this state, and nothing was counted for it.
fn is<S: Set>(state: S) -> impl FnOnce(&mut Thing<S>) {
    move |thing| thing.state = Some(state)
}

/// The thing changes to this state.
fn goes<S: Set>(state: S) -> impl FnOnce(&mut Thing<S>) {
    move |thing| {
        thing.state = Some(state);
        thing.changes += 1;
    }
}

fn goes_unknown<S: Set>(thing: &mut Thing<S>) {
    thing.state = None;
    thing.changes += 1;
}

fn counts<S: Set>(changes: u64) -> impl FnOnce(&mut Thing<S>) {
    move |thing| thing.changes = changes
}

fn ends<S: Set>(thing: &mut Thing<S>) {
    thing.call = Call::End;
}

fn asks<S: Set>(thing: &mut Thing<S>) {
    thing.call = Call::Ask;
}

fn has_the_time_of<S: Set>(calls_back: usize) -> impl FnOnce(&mut Thing<S>) {
    move |thing| thing.calls_back = calls_back
}

/// A case that begins with `told` in the store.
fn case<S: Set>(told: S, rows: impl IntoIterator<Item = Line<S>>) -> Result<(), Failure> {
    case_with(DAMPING, told, 0, rows)
}

fn case_with<S: Set>(
    damping: Damping,
    told: S,
    count: u64,
    rows: impl IntoIterator<Item = Line<S>>,
) -> Result<(), Failure> {
    let stored = Stored {
        damping,
        told,
        count,
    };
    run::<Service<S>>(noon(), stored, rows)
}

/// A look at every so many `seconds`, at a thing that is in each state of `spells` from that second on, which counts as a
/// change. What is told comes at the seconds of `told`, and nothing at any other look.
fn looks<S: Set>(
    spells: &[(u64, Option<S>)],
    (seconds, every): (Range<u64>, usize),
    told: &[(u64, Says<S>)],
) -> Vec<Line<S>> {
    let mut told = told.iter().peekable();
    let rows = seconds.step_by(every).map(|second| {
        let begun = spells.partition_point(|(from, _)| *from <= second) - 1;
        let state = spells[begun].1;
        let passes = if second == 0 { 0 } else { every as u64 };
        let row = after(Duration::from_secs(passes)).set(move |thing: &mut Thing<S>| {
            thing.state = state;
            thing.changes = begun as u64;
        });
        match told.next_if(|(at, _)| *at == second) {
            Some((_, says)) => row.expect(*says),
            None => row.expect_nothing(),
        }
    });
    let rows = rows.collect();
    assert_eq!(told.next(), None, "no look has this second");
    rows
}
