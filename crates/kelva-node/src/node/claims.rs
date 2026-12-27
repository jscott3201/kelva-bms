//! The end of every claim when the node stops.
//!
//! While no node runs nobody ends a claim in time, and a device keeps what was written to it for good. So a planned
//! stop releases all of them. It goes through the command path like any other release: the end is decided and on the
//! disk before the device is asked, and a slot that holds another writer's value is left as it is.
//!
//! The ends of all of them are decided first and then waited for. A device that is silent would else keep the others
//! from being decided. This goes on for as long as claims end, however many there are, and then until the ledger has
//! all of it on the disk.
//!
//! [`ClaimsLeft`] says what is left then. What is not over is in the ledger as a claim that is ending, and the next
//! start goes on with it.
//!
//! The command path can hang with the lock of the ledger in its hand. So each look at that can be given up (`aside.rs`).
//! While claims are released a look has as long as the device has to let go of a claim, because one that is only late must
//! not end the releases. They end with the first one that is given up. The last look, at what is left, has two seconds. When
//! that one is given up too, nobody knows [how many claims are left](ClaimsNotKnown).
//!
//! The driver can be late too when it is asked how it is, or never answer. That says nothing of its device, and claims may
//! go on ending. So the releases go on without that answer, and the driver is not asked again.

use std::sync::Arc;
use std::time::Duration;

use kelva_base::id::{ClaimId, PointId};
use kelva_drivers::contract::{DeviceState, NetworkState, ReadHalf};
use kelva_points::command::{
    Claim, ClaimState, Commands, NotAName, PersonName, ReleaseRequest, UnreadableClaim, Writer,
};
use kelva_points::text::FieldText;
use tokio::select;
use tokio::time::{Instant, sleep};
use tracing::{error, info, warn};

use super::aside::{READ, aside};

/// Who releases the claims, as the ledger keeps it. It knows no other writer than a person with a name yet.
const NAME: &str = "kelva-node";

/// Why, as the ledger keeps it.
const REASON: &str = "The node was stopped";

/// How long claims that are ending are left alone before the node asks for them again. That makes the next try of
/// each due at once, which would else come after a longer wait each time.
const ASK_AGAIN: Duration = Duration::from_secs(1);

/// How often the ledger is looked at meanwhile. It is in memory.
const LOOK: Duration = Duration::from_millis(50);

/// How long no claim may end before the releases are given up. A device that lets go of nothing for so long is there
/// and does not do it. A silent one is lost before, if the driver can say so. A look at the ledger may take as long.
pub(super) const PATIENCE: Duration = Duration::from_secs(20);

/// What the node still knows of its claims when it has stopped. A stop that leaves nothing gives none of either.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClaimsLeft {
    /// Every claim that is not over, and every one whose last state the store does not have, also when it is over. A
    /// command that was refused is not among them: nothing was sent for it.
    pub claims: Vec<ClaimLeft>,
    /// The claims whose rows in the ledger could not be read at the start. The node has released none of them.
    pub unreadable: Vec<UnreadableClaim>,
}

/// Why nobody knows how many claims of the node are left. There may be any number on the equipment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimsNotKnown {
    /// The node did not get as far as its ledger.
    NotOpened,
    /// The ledger could not be read when the node stopped, because command authority hangs with it.
    NotRead,
}

/// What the ledger says of the claims at one time.
pub(super) struct Seen {
    pub(super) open: Vec<Claim>,
    /// Those whose last state the disk does not have.
    pub(super) unrecorded: Vec<Claim>,
    pub(super) unreadable: Vec<UnreadableClaim>,
}

/// Reads the ledger. That takes its lock.
pub(super) type Ledger = Arc<dyn Fn() -> Seen + Send + Sync>;

/// The ledger of this command path.
pub(super) fn ledger_of(commands: &Commands) -> Ledger {
    let commands = commands.clone();
    Arc::new(move || Seen {
        open: commands.open_claims(),
        unrecorded: commands.unrecorded_claims(),
        unreadable: commands.unreadable_claims(),
    })
}

/// Looks at the ledger for the releases. `None` when it cannot be read for [`PATIENCE`].
async fn look(ledger: &Ledger) -> Option<Seen> {
    look_within(PATIENCE, ledger).await
}

async fn look_within(limit: Duration, ledger: &Ledger) -> Option<Seen> {
    let ledger = Arc::clone(ledger);
    aside(limit, move || ledger()).await
}

impl ClaimsLeft {
    /// Looks at the ledger, and says what is left. Nothing may change it any more.
    pub(super) async fn of(ledger: &Ledger) -> Result<Self, ClaimsNotKnown> {
        let Some(seen) = look_within(READ, ledger).await else {
            error!(
                "the ledger of the claims cannot be read, so nobody knows how many are left; the next start goes on with them"
            );
            return Err(ClaimsNotKnown::NotRead);
        };
        let left = Self::from(seen);
        left.tell();
        Ok(left)
    }

    /// How many claims may still have their values on the equipment. One that cannot be read counts, because nobody
    /// can say that it has none.
    #[must_use]
    pub fn on_the_equipment(&self) -> usize {
        let open = self.claims.iter().filter(|claim| claim.state.is_open());
        let is_listed = |row: &UnreadableClaim| {
            let is_it = |claim: &ClaimLeft| claim.state.is_open() && Some(claim.claim) == row.claim;
            self.claims.iter().any(is_it)
        };
        let unreadable = self.unreadable.iter().filter(|row| !is_listed(row));
        open.count() + unreadable.count()
    }

    /// How many claims the store has in another state than they are in.
    #[must_use]
    pub fn not_recorded(&self) -> usize {
        let claims = self.claims.iter();
        claims.filter(|claim| !claim.is_recorded).count()
    }

    /// Whether nothing is left, and the store knows that.
    #[must_use]
    pub const fn are_none(&self) -> bool {
        self.claims.is_empty() && self.unreadable.is_empty()
    }

    /// Says where somebody has to look.
    fn tell(&self) {
        for left in &self.claims {
            let (claim, point, state) = (left.claim, left.point, left.state.code());
            match (left.state.is_open(), left.is_recorded) {
                (true, true) => warn!(
                    %claim, %point, state,
                    "a claim is not released; the next start goes on with it if its device is on the loopback interface"
                ),
                (true, false) => error!(
                    %claim, %point, state,
                    "a claim is not released, and the store does not know how it stands; look at the point"
                ),
                (false, _) => error!(
                    %claim, %point, state,
                    "a claim is over, and the store does not know that; the next start takes it for one that stands"
                ),
            }
        }
        for row in &self.unreadable {
            tell_of_unreadable(row);
        }
    }
}

impl From<Seen> for ClaimsLeft {
    fn from(seen: Seen) -> Self {
        let over: Vec<_> = seen.unrecorded().filter(|it| !it.is_open()).collect();
        let claims = seen.open.into_iter().chain(over);
        Self {
            claims: claims.map(ClaimLeft::from).collect(),
            unreadable: seen.unreadable,
        }
    }
}

impl Seen {
    /// The claims whose last state the disk does not have, without the commands that were refused. Nothing was sent for
    /// such a one, so it left nothing on the equipment that the next start would have to know of.
    fn unrecorded(&self) -> impl Iterator<Item = Claim> {
        let claims = self.unrecorded.iter();
        let claims = claims.filter(|claim| claim.state != ClaimState::Refused);
        claims.cloned()
    }
}

/// A claim that was not over when the node had stopped, or whose end the store does not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimLeft {
    /// The claim.
    pub claim: ClaimId,
    /// Its point.
    pub point: PointId,
    /// How it stood.
    pub state: ClaimState,
    /// Whether the ledger on the disk says the same.
    pub is_recorded: bool,
}

impl From<Claim> for ClaimLeft {
    fn from(claim: Claim) -> Self {
        Self {
            claim: claim.id,
            point: claim.point,
            state: claim.state,
            is_recorded: claim.is_recorded,
        }
    }
}

/// Says which row of the ledger needs a person.
pub(super) fn tell_of_unreadable(row: &UnreadableClaim) {
    let shown = |id: Option<String>| id.unwrap_or_else(|| "unreadable".to_owned());
    warn!(
        row = row.row,
        column = row.column,
        claim = shown(row.claim.map(|id| id.to_string())),
        point = shown(row.point.map(|id| id.to_string())),
        slot = row.slot,
        "a claim in the ledger cannot be read; the node never ends it, and writes nothing to its point"
    );
}

/// Who releases the claims at a stop.
pub(super) fn writer() -> Result<Writer, NotAName> {
    PersonName::new(NAME).map(Writer::PersonAsNamed)
}

/// Releases every claim, and comes back when that is over and the ledger has all of it on the disk. Nobody may ask
/// the command path for a write any more.
///
/// The releases are over when no claim is open any more, when the driver says that its device cannot be reached, or when
/// none has ended for [`PATIENCE`]. They are given up with `None` when the ledger cannot be read for as long.
///
/// Give it a limit, and drop it when the command path ends: without that it would wait for ever.
pub(super) async fn release_all(
    commands: &Commands,
    ledger: &Ledger,
    by: &Writer,
    driver: &Arc<dyn ReadHalf>,
) -> Option<()> {
    let claims = look(ledger).await?.open.len();
    if claims > 0 {
        info!(claims, "releasing every claim that is open");
    }
    decide_all(commands, ledger, by).await?;
    // The command path may still carry out a write that it had begun before the API ended, or have one of the node's own
    // in its line. A release overtakes that, and then it would make a claim that nobody releases. This goes behind it in
    // the same line.
    let _ = commands.time_was_lost(Duration::ZERO).await;
    decide_all(commands, ledger, by).await?;
    select! {
        over = until_all_are_over(commands, ledger, by, driver) => over?,
        over = until_none_ends(ledger) => over?,
    }
    let waiting = look(ledger).await?.unrecorded().count();
    if waiting > 0 {
        info!(
            unrecorded = waiting,
            "waiting until the store has the ends of the claims"
        );
    }
    while look(ledger).await?.unrecorded().next().is_some() {
        sleep(LOOK).await;
    }
    Some(())
}

/// Asks for the ends of all claims until each one is decided. That needs no device, and a claim that has its end in
/// the ledger is released by the next start, whatever comes in between.
async fn decide_all(commands: &Commands, ledger: &Ledger, by: &Writer) -> Option<()> {
    loop {
        ask(commands, ledger, by).await?;
        if look(ledger).await?.open.iter().all(is_decided) {
            return Some(());
        }
        sleep(LOOK).await;
    }
}

const fn is_decided(claim: &Claim) -> bool {
    claim.ending.is_some()
}

/// Asks for the end of every claim that is open, and waits for what the command path says.
async fn ask(commands: &Commands, ledger: &Ledger, by: &Writer) -> Option<()> {
    let mut open = look(ledger).await?.open;
    // Its line holds fewer than there may be claims, and refuses the others. Those that are decided can wait.
    open.sort_by_key(is_decided);
    // Each is asked for when this is called, and not first when the answer is waited for.
    let answers = open.into_iter().map(|claim| {
        commands.release(ReleaseRequest {
            claim: claim.id,
            by: by.clone(),
            reason: Some(FieldText::new(REASON)),
        })
    });
    let answers: Vec<_> = answers.collect();
    for answer in answers {
        // The ledger says what came of it, and whoever is left is asked for again.
        let _ = answer.await;
    }
    Some(())
}

/// Asks for the claims again and again, until none is open any more or the driver says that its device cannot be reached.
async fn until_all_are_over(
    commands: &Commands,
    ledger: &Ledger,
    by: &Writer,
    driver: &Arc<dyn ReadHalf>,
) -> Option<()> {
    let (mut looks, mut driver_hangs) = (0, false);
    while !look(ledger).await?.open.is_empty() {
        sleep(LOOK).await;
        looks += 1;
        // A limit around the looks would leave one behind each time that the ledger hangs.
        if LOOK * looks >= ASK_AGAIN {
            looks = 0;
            // Each look that is given up keeps its thread, so there is one of these at most.
            if !driver_hangs {
                match may_answer(driver).await {
                    Some(true) => {}
                    Some(false) => return Some(()),
                    None => driver_hangs = true,
                }
            }
            ask(commands, ledger, by).await?;
        }
    }
    Some(())
}

/// Waits until no claim has ended for [`PATIENCE`].
async fn until_none_ends(ledger: &Ledger) -> Option<()> {
    #[expect(
        clippy::disallowed_methods,
        reason = "how long the node has tried; the port would count a suspend too, in which no \
                  device could let go of a claim"
    )]
    let now = Instant::now;
    let (mut open, mut since) = (look(ledger).await?.open.len(), now());
    while now() - since < PATIENCE {
        sleep(LOOK).await;
        let still_open = look(ledger).await?.open.len();
        if still_open < open {
            since = now();
        }
        open = still_open;
    }
    Some(())
}

/// Whether there is any use in waiting. A device that the driver counts as lost has had its try, and one that was
/// replaced gets none. `None` when the driver does not say how it is for [`READ`].
///
/// This asks the driver, and does not go by the [copy](ReadHalf::health_copy) that it has left. A release hangs on the
/// answer: a device that has just come back may get no other try before the node is gone.
async fn may_answer(driver: &Arc<dyn ReadHalf>) -> Option<bool> {
    let driver = Arc::clone(driver);
    let health = aside(READ, move || driver.health()).await?;
    let may_answer = |state| matches!(state, DeviceState::NotAsked | DeviceState::Online);
    let is_there = health.devices.iter().any(|it| may_answer(it.state));
    Some(is_there && health.state != NetworkState::Stopped)
}
