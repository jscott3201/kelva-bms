//! The command path itself: it alone holds the write half of a driver, and it alone writes to the ledger.

mod releasing;
mod writing;

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::clock::trust::BootWait;
use kelva_base::clock::{Clock, Moment, MonotonicTime};
use kelva_base::id::{ClaimId, DeviceId, PointId};
use kelva_base::store::Store;
use kelva_base::supervision::{Calls, Heartbeat, Pass};
use kelva_drivers::contract::{
    Levels, NotSent, Pending, ReleaseOrder, WriteBlocked, WriteHalf, WritePlace,
};
use tokio::sync::mpsc;
use tokio::time::sleep;
use tracing::{info, warn};

use self::releasing::First;
use super::claim::{Claim, Hold, Orphan, Outcome, Sent};
use super::handle::{Asked, LossRefused, NodeCommands, Order, Release};
use super::held::{Held, Step};
use super::ledger::{Ledger, to_the_microsecond};
use super::level::LevelTable;
use super::loopback::is_on_loopback;
use super::settings::{Boot, CommandSettings, StartRefused};
use super::verdict::held_by;
use crate::point::{Accepts, Point};

/// How often the worker looks whether something is due.
const TICK: Duration = Duration::from_secs(1);

/// How long a claim is left alone after its slot was read.
const LOOK_AGAIN: Duration = Duration::from_secs(60);

/// How long the first wait is after a device did not answer. Each wait is twice the one before.
const FIRST_WAIT: Duration = Duration::from_secs(1);

/// The longest wait between two tries. Nothing tells the node that a device which answers would do now what it
/// did not do before, and until then a value stays on the equipment that has no right to be there.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// The longest wait for a device that counts as lost. One try there takes many seconds, in which nothing else is
/// done. What the driver hears of the device again ends the wait.
const LONGEST_WAIT_WHILE_LOST: Duration = Duration::from_secs(5 * 60);

/// After this time an end that was not brought about is marked for a person. The tries go on.
const ABANDONED_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// How long an end that is not tried goes before the node stores how long it has been under way, for that alone.
/// Each try stores it as well, and comes sooner while the device can be asked. So a start in another run of the
/// boot clock loses about this much of it, beside the time that the machine was off: this and one step of the
/// path, which may sit in a call to a device, and more while the disk fails, since nothing is stored then. The
/// count adds no change of the ledger to the tries, and none to an end that is marked already.
const COUNT_EVERY: Duration = LONGEST_WAIT_WHILE_LOST.saturating_mul(2);

/// How long this path waits for the clock after a restart of the machine when nobody says that the wait is over. The clock's
/// own wait ends after two minutes, but only what looks at the clock can say so, and nothing watches that. Without a limit
/// here a claim would stay in force for as long as it hangs. It is far above the two minutes, so that it does not decide
/// while the clock is looked at. Whoever makes those longer, or a setting, has to look at this one.
///
/// There is one exception: when the process stood still until the limit was over, this path can step before the next look
/// at the clock, and then releases a claim that had time left, even if the time service has set the clock meanwhile. That
/// stays as it is, because it is rare and errs towards a release.
const LONGEST_WAIT_FOR_THE_CLOCK: Duration = Duration::from_secs(10 * 60);

/// The most writes that wait, and the most releases. Each have a line of their own, so that no write takes the
/// place of a release.
const MOST_WAITING: usize = 64;

/// The one path by which the node changes anything on a device.
///
/// It takes the write half of a driver **by value**. A driver has one, and nothing leads from any other
/// half to it, so nobody else can write. What others have are [`Commands`](super::Commands).
///
/// It does one thing at a time: a request, or one read or release that is due. So two writes to one point
/// keep their order, and nothing else of the node touches a slot between the read and the write of it. The
/// regular reads of the driver go on beside it.
///
/// Writes are carried out in the order in which they were asked for, unless the part of the node that asked is over by
/// then: [`Commands`](super::Commands) says what that is. A release does not wait for them: its end is
/// decided and stored before the device is asked for anything new. [`release`](super::Commands::release) says what that
/// means for a write to the same point.
///
/// [`run`](Self::run) has to run for as long as the node does. **Without it no write ends in time**: treat
/// its end as a failure of the node.
///
/// **One path for each process and store, for as long as the process runs.** To the ledger and the device its end
/// together with the process is the same as a loss of power, at any moment. To drop it and open another one in the
/// same process is not: a change that the disk has not answered yet goes on by itself, and may come after the new
/// path has read the ledger.
pub struct CommandPath {
    device: Box<dyn WriteHalf>,
    clock: Clock,
    table: LevelTable,
    boot: Boot,
    /// When this path stops [waiting for the clock](LONGEST_WAIT_FOR_THE_CLOCK), whatever is said of it.
    waits_until: MonotonicTime,
    /// The points that may be written, and those that have a claim from before.
    spots: BTreeMap<PointId, Spot>,
    ledger: Ledger,
    /// How long a write without an answer may still land, as the driver says.
    in_flight: Duration,
    /// The calls that the driver makes for an order.
    calls: Calls,
    /// How often the driver had lost each device that a slot was on at the last look for losses. Every slot on it
    /// has heard of these.
    losses: BTreeMap<DeviceId, u64>,
    orders: mpsc::Receiver<Order>,
    releases: mpsc::Receiver<Release>,
    /// The releases that were taken from their line and are not decided.
    waiting: Vec<Release>,
    first: Option<First>,
    /// Whose turn it is. Whoever had the last one is at the back.
    turns: [Turn; 3],
}

impl fmt::Debug for CommandPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandPath")
            .field("spots", &self.spots)
            .finish_non_exhaustive()
    }
}

/// The kinds of work that take turns at the device. [`CommandPath::due`] says how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    /// The first try for a release that somebody waits for.
    First,
    /// The next try for another claim that is to end.
    End,
    /// The read of the slots of a point.
    Read,
}

/// What the command path has to do with one point.
#[derive(Debug)]
struct Spot {
    /// The point, when it may be written.
    allowed: Option<Point>,
    /// Its claim that is not over. There is one at most.
    held: Option<Held>,
    /// When its slots are read next. `None` when nothing is there to look for.
    due: Option<MonotonicTime>,
    /// How long to wait after the next try that fails.
    wait: Duration,
    /// Where its slots were at the last look for losses, if the driver knew that.
    place: Option<WritePlace>,
    /// Whether the slots were not read at `place` since the start, since the device was lost, or since they came
    /// to `place`.
    is_unread: bool,
    /// How its device could be reached when that was last looked at.
    reach: Reach,
}

/// Whether the device of a point can be asked for what its slots hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    /// No: the driver does not run, or another device is in the place of the configured one. Or the point has a
    /// claim, and its device is not on loopback.
    Nothing,
    /// The driver counts it as lost. It may be there all the same, if it does not answer for the points that
    /// are collected. So a release is tried, now and then, and whoever only wants to look waits.
    Lost,
    /// Yes, by all that is known.
    There,
}

impl Spot {
    const fn new(allowed: Option<Point>, held: Option<Held>, now: MonotonicTime) -> Self {
        Self {
            allowed,
            held,
            due: Some(now),
            wait: FIRST_WAIT,
            place: None,
            is_unread: true,
            reach: Reach::Nothing,
        }
    }

    /// Something is to be done now, and the device may do what it did not do before.
    fn hurry(&mut self, now: MonotonicTime) {
        self.advance(now);
        self.wait = FIRST_WAIT;
    }

    /// Something is to be done now, and what is known of the device is as it was. One that waits for its turn
    /// already keeps its place.
    fn advance(&mut self, now: MonotonicTime) {
        self.due = Some(self.due.map_or(now, |due| due.min(now)));
    }

    /// The device gave no answer that says how things stand.
    fn try_later(&mut self, now: MonotonicTime) {
        let longest = match self.reach {
            Reach::Lost => LONGEST_WAIT_WHILE_LOST,
            Reach::Nothing | Reach::There => LONGEST_WAIT,
        };
        self.due = Some(now.saturating_add(self.wait));
        self.wait = self.wait.saturating_mul(2).min(longest);
    }

    fn is_to_end(&self) -> bool {
        self.held.as_ref().is_some_and(Held::is_ending)
    }

    fn look_again(&mut self, now: MonotonicTime) {
        self.due = Some(now.saturating_add(LOOK_AGAIN));
        self.wait = FIRST_WAIT;
    }
}

/// Whether something can be written to `point`, by what is declared of it.
fn is_writable(point: &Point) -> bool {
    let takes_some = match &point.accepts {
        Accepts::Number { range, .. } => range.as_ref().is_some_and(|range| {
            range.start().is_finite() && range.end().is_finite() && !range.is_empty()
        }),
        Accepts::Multistate { range } => range.as_ref().is_some_and(|range| !range.is_empty()),
        Accepts::Boolean => true,
        Accepts::Text => false,
    };
    takes_some && point.enabled
}

impl CommandPath {
    /// Opens the ledger in the node's `store`, and takes up every claim in it that is not over. The table is
    /// made when it is not there. Nothing is sent before [`run`](Self::run), which marks `heartbeat`. The
    /// [`NodeCommands`] are the node's own, and each part that commands has [its own](NodeCommands::for_part) from
    /// them.
    ///
    /// It waits for the disk, and up to five seconds for another connection. Open one only for a store, and no
    /// second one after it in the same process.
    ///
    /// # Errors
    ///
    /// [`StartRefused`]. A claim that cannot be read is no reason: every other one has to end in time. It is
    /// [listed](super::Commands::unreadable_claims), and nothing is written to its point.
    pub fn open(
        settings: CommandSettings,
        device: Box<dyn WriteHalf>,
        store: &Store,
        clock: Clock,
        heartbeat: Heartbeat,
    ) -> Result<(Self, NodeCommands), StartRefused> {
        // The wait first, as in each step: when it is over, the reading is from after that.
        let wait = settings.boot.clock.now().wait;
        // The one answer for every claim. The clock may be synchronised while the ledger opens.
        let now = settings.boot.clock.read(&clock);
        let mut spots = BTreeMap::new();
        for point in settings.allowed {
            if !is_writable(&point) {
                return Err(StartRefused::NotWritable(point.id));
            }
            match spots.entry(point.id) {
                Entry::Occupied(_) => return Err(StartRefused::AllowedTwice(point.id)),
                Entry::Vacant(spot) => {
                    spot.insert(Spot::new(Some(point), None, now.moment.monotonic()));
                }
            }
        }
        let (mut ledger, open) =
            Ledger::open(store, clock.clone(), heartbeat).map_err(StartRefused::Ledger)?;
        let in_flight = device.in_flight();
        for (claim, earlier) in open {
            let point = claim.point;
            let held = Held::resumed(claim, earlier, &settings.boot.id, in_flight, now, wait);
            ledger.keep(vec![held.claim.clone()]);
            let spot = spots.entry(point);
            let spot = spot.or_insert_with(|| Spot::new(None, None, now.moment.monotonic()));
            spot.held = Some(held);
        }
        let held = spots.values().filter_map(|spot| spot.held.as_ref());
        let claims = held.filter(|held| held.is_itself_undecided()).count();
        if claims > 0 {
            info!(
                claims,
                "claims from before the machine started wait until its clock is known"
            );
        }
        let view = ledger.view();
        view.expect_orphans(spots.keys().copied());
        let reader = view.reader();
        let reader = reader.map_err(|error| StartRefused::Ledger(error.into()))?;
        let (sender, orders) = mpsc::channel(MOST_WAITING);
        let (releaser, releases) = mpsc::channel(MOST_WAITING);
        let commands = NodeCommands::new(sender, releaser, view, Arc::new(reader));
        let mut path = Self {
            losses: BTreeMap::new(),
            in_flight,
            calls: device.calls(),
            device,
            clock,
            table: settings.table,
            boot: settings.boot,
            waits_until: now
                .moment
                .monotonic()
                .saturating_add(LONGEST_WAIT_FOR_THE_CLOCK),
            spots,
            ledger,
            orders,
            releases,
            waiting: Vec::new(),
            first: None,
            turns: [Turn::First, Turn::End, Turn::Read],
        };
        let places = path.places();
        path.losses = path.losses_at(&places);
        for (spot, (_, place)) in path.spots.values_mut().zip(places) {
            spot.place = place;
        }
        Ok((path, commands))
    }

    /// Works until it is dropped: it ends what is due, looks at what is in force, and carries out what
    /// [`Commands`](super::Commands) ask for.
    pub async fn run(mut self) -> Infallible {
        // Nobody can ask any more when a line is closed. What is in force still has to end.
        let (mut are_orders_open, mut are_releases_open) = (true, true);
        self.step().await;
        loop {
            let now = self.clock.now().monotonic();
            let wait = match self.due(now) {
                Some(_) => Duration::ZERO,
                None => TICK,
            };
            let mut order = None;
            tokio::select! {
                biased;
                release = self.releases.recv(), if are_releases_open => {
                    are_releases_open = release.is_some();
                    self.waiting.extend(release);
                }
                next = self.orders.recv(), if are_orders_open => {
                    are_orders_open = next.is_some();
                    order = next;
                }
                () = sleep(wait) => {}
            }
            self.decide_releases().await;
            // While somebody waits for a release, there are two turns for each write.
            if self.first.is_some() {
                self.step().await;
            }
            if let Some(order) = order.or_else(|| self.orders.try_recv().ok()) {
                // Each write waits long for a store that is busy or slow. So the ends that are due go before it, for as
                // long as the ledger rests now: a second and a step at most. A step may begin another rest, which is for
                // the ends after this write.
                let rest = self.ledger.rests_until();
                while rest.is_some_and(|until| self.clock.now().monotonic() < until)
                    && self.is_an_end_due()
                {
                    self.step().await;
                }
                self.carry_out(order).await;
            }
            self.step().await;
        }
    }

    /// Does what is due at this moment: every end is decided, and one slot is read or released.
    async fn step(&mut self) {
        // First, so that the time of a claim is over in this very step if it is.
        self.judge_what_waited().await;
        let now = self.clock.now();
        self.notice_losses(now).await;
        self.end_what_is_over(now).await;
        // Not before that: what a write has just waited for the store, an end that came meanwhile has waited too.
        if !self.is_an_end_due() {
            self.ledger.no_end_waits();
        }
        self.ledger.retry().await;
        self.decide_releases().await;
        if let Some((had, point)) = self.due(self.clock.now().monotonic()) {
            self.turns.sort_by_key(|turn| *turn == had);
            self.visit(point).await;
        }
    }

    /// Whose turn it is at `now`, and the point whose slot is to be read or released, if there is one.
    ///
    /// What cannot be asked now is not due. It becomes due as soon as it can be, without a wait.
    ///
    /// One at a time is given to the driver, and the next one when that has come to its end. So however many
    /// claims end together, the regular reads of the device go on between two of them.
    ///
    /// **Three kinds of work take turns, without an exception**: the first try for a release that somebody waits
    /// for, the next try for another claim that is to end, and the read of a slot. Whoever had the last turn goes
    /// to the back, and a kind with nothing to do is passed over. So each waits for two calls of the others at
    /// most, whatever people ask for and however often.
    ///
    /// Within a kind the point goes first that has been due for the longest time, also when devices get lost all
    /// the time. So when a kind has `n` points that are due, each of them is asked after `3 * n` calls at most. A
    /// write may take place between two turns.
    ///
    /// The first try for a release is made whatever is known of the device.
    fn due(&self, now: MonotonicTime) -> Option<(Turn, PointId)> {
        self.turns.iter().find_map(|turn| {
            let point = match turn {
                Turn::First => self.first.as_ref().map(|first| first.point),
                Turn::End => self.longest_due(true, now),
                Turn::Read => self.longest_due(false, now),
            };
            Some((*turn, point?))
        })
    }

    /// The point that has been due for the longest time, of those that have a claim which `is_to_end`, or of the
    /// others. The one that has a turn of its own is not among them.
    fn longest_due(&self, is_to_end: bool, now: MonotonicTime) -> Option<PointId> {
        let first = self.first.as_ref().map(|first| first.point);
        let due = self.spots.iter().filter_map(|(point, spot)| {
            let due = spot.due.filter(|due| *due <= now)?;
            (spot.is_to_end() == is_to_end && Some(*point) != first).then_some((due, *point))
        });
        let can_be_asked = |point| match self.reach(point) {
            Reach::Nothing => false,
            Reach::Lost => is_to_end,
            Reach::There => true,
        };
        let longest = due.filter(|(_, point)| can_be_asked(*point)).min();
        longest.map(|(_, point)| point)
    }

    /// Whether the slot of a claim that is to end can be released now, or somebody waits for the first try of that.
    fn is_an_end_due(&self) -> bool {
        let now = self.clock.now().monotonic();
        self.first.is_some() || self.longest_due(true, now).is_some()
    }

    fn reach(&self, point: PointId) -> Reach {
        self.reach_at(point, self.place(point).ok().as_ref())
    }

    /// The same for a point whose slots are at `place`, if the driver knows that.
    fn reach_at(&self, point: PointId, place: Option<&WritePlace>) -> Reach {
        let Some(place) = place else {
            return Reach::Nothing;
        };
        if self.device.may_release(place).is_err() {
            return Reach::Nothing;
        }
        // The node writes to devices on loopback alone, so the slots of one at another address say nothing of the
        // claim. A point without a claim is only read, wherever its device is.
        if self.has_claim(point) && !self.is_on_loopback(place) {
            return Reach::Nothing;
        }
        match self.device.may_write(place.device) {
            Err(WriteBlocked::DeviceLost(_)) => Reach::Lost,
            // That nothing may be written for another reason does not matter here.
            _ => Reach::There,
        }
    }

    fn has_claim(&self, point: PointId) -> bool {
        self.spots
            .get(&point)
            .is_some_and(|spot| spot.held.is_some())
    }

    fn is_on_loopback(&self, place: &WritePlace) -> bool {
        is_on_loopback(self.device.address_of(place.device).as_ref())
    }

    /// The claims that this path can neither look at nor end, because their device is not on the loopback interface
    /// now, each with its point. They stay open, and are to end when their time comes, until the node starts with
    /// the device on loopback again. A claim whose device changed its instance together with its address is not among
    /// them, because its place has no name any more: only the node's line on a claim from before this start names it.
    ///
    /// Read it before [`run`](Self::run). The driver never changes where a device is.
    #[must_use]
    pub fn claims_off_loopback(&self) -> Vec<(ClaimId, PointId)> {
        let claims = self.spots.iter().filter_map(|(point, spot)| {
            let place = self.place(*point).ok()?;
            let claim = spot.held.as_ref()?.claim.id;
            (!self.is_on_loopback(&place)).then_some((claim, *point))
        });
        claims.collect()
    }

    /// Where the slots of each point are, as far as the driver knows that.
    fn places(&self) -> Vec<(PointId, Option<WritePlace>)> {
        let points = self.spots.keys();
        let places = points.map(|point| (*point, self.place(*point).ok()));
        places.collect()
    }

    /// How often the driver has lost each device that has one of `places`. It is asked once for each.
    fn losses_at(&self, places: &[(PointId, Option<WritePlace>)]) -> BTreeMap<DeviceId, u64> {
        let places = places.iter().filter_map(|(_, place)| place.as_ref());
        let devices: BTreeSet<_> = places.map(|place| place.device).collect();
        let losses = devices.into_iter();
        losses
            .map(|device| (device, self.device.losses(device)))
            .collect()
    }

    /// Puts the claims on each device in doubt that the driver has lost since the last time, or cannot ask now.
    /// The slots of a point without a claim are to be read again as well, because something may be left there. A
    /// slot is read, or released, as soon as its device is back.
    ///
    /// The same goes for a point whose slots are at another place than the last time, or at one again. So nothing
    /// has to be known of the losses that its device had before, and the count of a device without a slot is not
    /// kept. Nothing of it touches another device.
    async fn notice_losses(&mut self, now: Moment) {
        let places = self.places();
        // Before any slot hears of it: what is lost from here on is for the next time.
        let losses = self.losses_at(&places);
        let has_grown = |(device, count): (&DeviceId, &u64)| {
            let last = self.losses.get(device)?;
            (count != last).then_some(*device)
        };
        let lost: BTreeSet<_> = losses.iter().filter_map(has_grown).collect();
        let mut changed = Vec::new();
        for (point, place) in places {
            let reach = self.reach_at(point, place.as_ref());
            let is_lost = place
                .as_ref()
                .is_some_and(|place| lost.contains(&place.device));
            let Some(spot) = self.spots.get_mut(&point) else {
                continue;
            };
            let has_moved = place.is_some() && place != spot.place;
            spot.place = place;
            let was = std::mem::replace(&mut spot.reach, reach);
            if is_lost || has_moved || reach != was {
                spot.is_unread = true;
                spot.hurry(now.monotonic());
            }
            if let Some(held) = &mut spot.held
                && spot.is_unread
                && held.lost()
            {
                changed.push(held.claim.clone());
            }
        }
        // Every slot on these devices has heard of it.
        self.losses = losses;
        self.record(changed).await;
    }

    /// Decides how long each claim from before a restart of the machine still lasts, as soon as the node does not wait
    /// for its clock any more. Until then such a claim has no end by time, and **nothing is written to its slot for the
    /// sake of time**. The wait ends in any case: this path goes on without the clock when it has waited for
    /// [too long](LONGEST_WAIT_FOR_THE_CLOCK).
    ///
    /// All of them are judged by one reading, which is taken after the answer about the wait, and stored in one change. The
    /// same reading says whether this path has waited for too long. Such a clock is not trusted, unless that has come since
    /// the answer. Each step asks for the answer, since nobody tells the path when it comes.
    async fn judge_what_waited(&mut self) {
        let mut held = self.spots.values().filter_map(|spot| spot.held.as_ref());
        if !held.any(Held::is_undecided) {
            return;
        }
        let is_waiting = self.boot.clock.now().wait == BootWait::Waiting;
        let now = self.boot.clock.read(&self.clock);
        if is_waiting {
            if now.moment.monotonic() < self.waits_until {
                return;
            }
            warn!(
                waited_s = LONGEST_WAIT_FOR_THE_CLOCK.as_secs(),
                "claims from before the machine started wait no longer, because the wait for the clock does not end"
            );
        }
        let mut changed = Vec::new();
        for spot in self.spots.values_mut() {
            let was_to_end = spot.is_to_end();
            if let Some(held) = &mut spot.held {
                changed.extend(held.judge(now));
            }
            if spot.is_to_end() && !was_to_end {
                spot.hurry(now.moment.monotonic());
            }
        }
        self.record(changed).await;
    }

    /// Decides every end whose time has come. This alone ends a claim by time, and by the boot clock alone. It
    /// also marks an end that has been under way for a day, and stores how long one has been that nothing else
    /// stored for a while.
    async fn end_what_is_over(&mut self, now: Moment) {
        let mut changed = Vec::new();
        for spot in self.spots.values_mut() {
            let Some(held) = &mut spot.held else {
                continue;
            };
            let is_expired = held.expire(now);
            let is_marked = held.abandon(ABANDONED_AFTER, now.monotonic());
            let is_counted = held.count_after(COUNT_EVERY, now.monotonic());
            if is_expired || is_marked || is_counted {
                changed.push(held.claim.clone());
            }
            if is_expired {
                spot.hurry(now.monotonic());
            }
        }
        self.record(changed).await;
    }

    async fn record(&mut self, claims: Vec<Claim>) {
        if !claims.is_empty() {
            if self.is_an_end_due() {
                self.ledger.ends_wait();
            }
            self.ledger.record(claims).await;
        }
    }

    /// Releases the slot of the claim on `point` if that is to end, and reads the slots of the point else.
    async fn visit(&mut self, point: PointId) {
        if self.spots.get(&point).is_some_and(Spot::is_to_end) {
            self.release(point).await;
        } else {
            self.look(point).await;
        }
        self.answer_the_first(point);
    }

    /// Where the claim on `point` was written, wherever the point is now. Without a claim it is where the
    /// point is.
    fn place(&self, point: PointId) -> Result<WritePlace, NotSent> {
        match self.hold(point) {
            Some(hold) => self.device.place_named(&hold.place),
            None => self.device.place_of(point),
        }
    }

    /// What the claim on `point` holds, if there is one that is not over.
    fn hold(&self, point: PointId) -> Option<&Hold> {
        let held = self.spots.get(&point)?.held.as_ref()?;
        held.claim.hold.as_ref()
    }

    /// Reads the slots of `point`, and takes what that means for its claim.
    async fn look(&mut self, point: PointId) {
        let place = self.place(point);
        let levels = match place.clone() {
            Ok(place) => self.answer(self.device.inspect(place)).await,
            Err(error) => Err(error),
        };
        let now = self.clock.now();
        let Some(spot) = self.spots.get_mut(&point) else {
            return;
        };
        let (step, levels) = match (spot.held.take(), levels) {
            (Some(held), Ok(levels)) => (held.looked(&levels, now), Some(levels)),
            (None, Ok(levels)) => ((None, Vec::new()), Some(levels)),
            (Some(mut held), Err(_)) => {
                let changed = held.doubt().then(|| held.claim.clone());
                ((Some(held), changed.into_iter().collect()), None)
            }
            (None, Err(_)) => ((None, Vec::new()), None),
        };
        let read_at = place.ok().filter(|_| levels.is_some());
        self.take(point, step, read_at, levels.as_ref(), now).await;
    }

    /// Tries to release the slot of the claim on `point`, whose end is decided.
    ///
    /// The driver reads the slot first, each time. So sending the same again is not repeating it blindly.
    async fn release(&mut self, point: PointId) {
        let now = self.clock.now();
        let place = self.place(point);
        let reach = self.reach(point);
        let Some(spot) = self.spots.get_mut(&point) else {
            return;
        };
        // When the device can be asked again, that is noticed.
        let Some(place) = place.ok().filter(|_| reach != Reach::Nothing) else {
            spot.try_later(now.monotonic());
            return;
        };
        let Some(held) = &mut spot.held else {
            return;
        };
        // The try is stored with how long the end has been under way.
        held.count(now.monotonic());
        let claim = &mut held.claim;
        let was = claim.release.sent;
        claim.release_tries = claim.release_tries.saturating_add(1);
        if was == Sent::No {
            // If the node stops from here on, nobody knows.
            claim.release.sent = Sent::Unknown;
        }
        let order = ReleaseOrder {
            claim: claim.id,
            place: place.clone(),
            level: claim.hold.as_ref().map(|hold| hold.slot),
            ours: held.ours(),
        };
        let claim = held.claim.clone();
        self.record(vec![claim]).await;
        self.decide_releases().await;
        let result = self.answer(self.device.release(order)).await;

        let now = self.clock.now();
        let Some(held) = self.take_held(point) else {
            return;
        };
        let levels = match &result {
            Ok(report) => report.after.as_ref().ok(),
            Err(why) => why.levels(),
        };
        let levels = levels.cloned();
        let step = held.released(result, was, self.in_flight, now);
        let read_at = levels.is_some().then_some(place);
        self.take(point, step, read_at, levels.as_ref(), now).await;
    }

    /// Waits for what the driver says to an order, or to a look. It shows that the path is alive for as long as each call
    /// that the driver makes for that keeps to its limit.
    async fn answer<T>(&mut self, order: Pending<'static, T>) -> T {
        let heartbeat = &self.ledger.heartbeat;
        heartbeat.while_calling(&self.calls, order).await
    }

    /// Takes the claim on `point` out, for what the device has just said of it.
    fn take_held(&mut self, point: PointId) -> Option<Held> {
        self.spots.get_mut(&point)?.held.take()
    }

    /// The claim as others see it, which is as it is here once it is on the disk.
    fn shown(&self, claim: Claim) -> Claim {
        self.ledger.view().shown(claim.id).unwrap_or(claim)
    }

    /// Takes over what became of the claim on `point`, and records it. `levels` is what was read last. `read_at` is
    /// where the driver has read the slots for this, if it did, also when its read after a write got lost.
    async fn take(
        &mut self,
        point: PointId,
        step: Step,
        read_at: Option<WritePlace>,
        levels: Option<&Levels>,
        now: Moment,
    ) {
        let (held, changed) = step;
        let orphans = levels.map(|levels| self.orphans(point, levels, held.as_ref(), now));
        // A write that nobody saw may still be on its way, for longer than the driver says, also when its claim
        // ended for another reason. It would show as a slot without a claim.
        let may_land = changed
            .iter()
            .any(|claim| !claim.is_open() && matches!(claim.outcome, Outcome::Failed(_)));
        if let Some(spot) = self.spots.get_mut(&point) {
            let is_elsewhere = read_at.is_some() && read_at != spot.place;
            spot.is_unread = is_elsewhere || (spot.is_unread && read_at.is_none());
            let is_settled = held.as_ref().is_none_or(Held::is_in_force);
            let has_orphans = orphans.as_ref().is_some_and(|found| !found.is_empty());
            let waits_until = held.as_ref().zip(levels);
            let waits_until = waits_until.and_then(|(held, levels)| held.waits_until(levels));
            if let Some(until) = waits_until {
                // What was read says nothing yet, or not everything. It does from then on.
                spot.due = Some(until.max(now.monotonic()));
                spot.wait = FIRST_WAIT;
            } else if !is_settled || levels.is_none() {
                spot.try_later(now.monotonic());
            } else if held.is_some() || has_orphans || may_land {
                spot.look_again(now.monotonic());
            } else {
                spot.due = None;
                spot.wait = FIRST_WAIT;
            }
            if is_elsewhere {
                // That says nothing of the slots at the place that is kept, also when the point is back there at the
                // next look for losses.
                spot.hurry(now.monotonic());
            }
            spot.held = held;
        }
        if let Some(orphans) = orphans {
            self.ledger.view().show_orphans(point, orphans);
        }
        if let Some(first) = &mut self.first {
            first.follow(&changed);
        }
        self.record(changed).await;
    }

    /// The slots of the node's levels that hold a value, but for the one of the claim.
    fn orphans(
        &self,
        point: PointId,
        levels: &Levels,
        held: Option<&Held>,
        now: Moment,
    ) -> Vec<Orphan> {
        let own = held.map(Held::slot);
        let in_use = levels.in_use.iter().filter(|(slot, _)| Some(*slot) != own);
        let orphans = in_use.filter_map(|(slot, value)| {
            Some(Orphan {
                point,
                level: self.table.level_at(*slot)?,
                slot: *slot,
                held: held_by(value),
                seen: to_the_microsecond(now.civil()),
            })
        });
        orphans.collect()
    }

    /// Carries out one order to its end, unless the part of the node that asked is over.
    ///
    /// **Here and nowhere else is that looked at**, once for each order and before anything of it is looked up. An order
    /// may have waited for long, so the look does not come when it is asked for or taken from the line. What passes here
    /// has begun, and nothing refuses it half way because the part ends meanwhile. A release does not come here.
    async fn carry_out(&mut self, order: Order) {
        let may_begin = order.pass.as_ref().is_none_or(Pass::is_good);
        // Whoever asked may be gone. What was asked is done all the same.
        match order.what {
            Asked::Write(request, answer) => {
                let told = if may_begin {
                    self.write(*request).await
                } else {
                    self.part_has_ended(&request).await
                };
                let _ = answer.send(told);
            }
            Asked::TimeWasLost(length, answer) => {
                let told = if may_begin {
                    self.shorten(length).await;
                    Ok(())
                } else {
                    Err(LossRefused::PartEnded)
                };
                let _ = answer.send(told);
            }
        }
    }

    async fn shorten(&mut self, length: Duration) {
        let now = self.clock.now();
        let held = self
            .spots
            .values_mut()
            .filter_map(|spot| spot.held.as_mut());
        let changed = held
            .flat_map(|held| held.shorten(length, now.monotonic()))
            .collect();
        self.record(changed).await;
    }
}
