//! What everybody else has of the command path.

use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::id::{ClaimId, PointId};
use kelva_base::store::StoreError;
use tokio::sync::{mpsc, oneshot};
use tokio::task::spawn_blocking;

use super::check::refused;
use super::claim::{Claim, Orphans, Outcome, Refusal, Refused, Sent, UnreadableClaim};
use super::ledger::{View, is_same_request};
use super::level::Level;
use super::request::{ReleaseRequest, WriteRequest};
use super::settings::LedgerError;
use super::told::tell_of_unrecorded;

/// Asks the [command path](super::CommandPath) for a write or a release, and reads the ledger. Clone it
/// freely.
///
/// It cannot write by itself: it hands each request on, and the command path alone decides. A request is
/// taken when the method is called, so two writes keep their order, and a [release](Self::release) overtakes the
/// writes that wait. Whoever does not wait for the answer takes nothing back: the request is carried out to its
/// end, and the ledger says how that was.
#[derive(Clone, Debug)]
pub struct Commands {
    orders: mpsc::Sender<Order>,
    releases: mpsc::Sender<Release>,
    view: Arc<View>,
}

/// What the command path is asked to do.
#[derive(Debug)]
pub(super) enum Order {
    Write(Box<WriteRequest>, oneshot::Sender<Answer>),
    TimeWasLost(Duration, oneshot::Sender<()>),
}

/// A release that was asked for.
#[derive(Debug)]
pub(super) struct Release {
    pub(super) request: ReleaseRequest,
    /// Gets what [`Commands::release`] answers.
    pub(super) answer: oneshot::Sender<Result<Claim, ReleaseRefused>>,
}

/// What came of a request to write.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// What came of it.
    pub outcome: Outcome,
    /// Whether a request that writes went out to the device.
    pub sent: Sent,
    /// The claim, as it stands now. `None` when the ledger has nothing of the request: too many waited, or
    /// the storage fails for a while already. It is `None` as well when the command path ended before it
    /// answered, and then nothing is known. Ask again with the same key.
    pub claim: Option<Claim>,
}

impl From<Claim> for Answer {
    fn from(claim: Claim) -> Self {
        Self {
            outcome: claim.outcome.clone(),
            sent: claim.write.sent,
            claim: Some(claim),
        }
    }
}

impl Answer {
    /// Refuses a write on `point` at `level` of which the ledger has nothing, and the log says so.
    pub(super) fn unrecorded(point: PointId, level: Level, why: Refused) -> Self {
        tell_of_unrecorded(point, level, why.rule);
        Self {
            outcome: Outcome::Refused(why),
            sent: Sent::No,
            claim: None,
        }
    }
}

impl Commands {
    pub(super) const fn new(
        orders: mpsc::Sender<Order>,
        releases: mpsc::Sender<Release>,
        view: Arc<View>,
    ) -> Self {
        Self {
            orders,
            releases,
            view,
        }
    }

    /// Asks for a write, and waits for what came of it: as long as the requests before it take, and then
    /// for as long as the device may take to answer.
    pub fn write(&self, request: WriteRequest) -> impl Future<Output = Answer> + Send + use<> {
        let (answer, answered) = oneshot::channel();
        let (point, level) = (request.point, request.level);
        let taken = self
            .orders
            .try_send(Order::Write(Box::new(request), answer));
        async move {
            let unknown = Answer {
                outcome: Outcome::Unknown,
                sent: Sent::Unknown,
                claim: None,
            };
            match taken {
                Ok(()) => answered.await.unwrap_or(unknown),
                Err(mpsc::error::TrySendError::Full(_)) => {
                    let text = "too many requests wait already";
                    Answer::unrecorded(point, level, refused(Refusal::TooManyWaiting, text))
                }
                Err(mpsc::error::TrySendError::Closed(_)) => unknown,
            }
        }
    }

    /// Ends a claim. The end is decided when this answers, and the claim says whether its slot was seen
    /// without the value already and nothing that was sent for it can still land: it is
    /// [over](super::ClaimState::Over) then, and [ending](super::ClaimState::Ending) else. The command path goes
    /// on trying by itself.
    ///
    /// # When it is decided
    ///
    /// Before the device is asked for anything new, and it is stored then too. So it waits for the one call that is
    /// running, however many writes and releases wait, and a node that stops after that goes on with the release
    /// when it starts again. While the [storage fails](Self::storage_error) the end is only in memory, and
    /// [`Claim::is_recorded`] says so. The same is so for about a second when the store is slow.
    ///
    /// # When it answers
    ///
    /// After the first try to release the slot, so on a device that answers the claim is over. That holds for one
    /// release at a time. Those that are decided before its answer are answered as soon as their end is stored, and
    /// the claim is ending. So is one that was ending before: its next try is due now, and nothing more is sent for
    /// a second release.
    ///
    /// The first try takes turns with the next tries for other claims that are to end, and with the reads of slots.
    /// So it waits for one of each at most and for as many writes, and no number of releases keeps another claim
    /// from its end.
    ///
    /// # Beside a write to the same point
    ///
    /// A release comes before each write that waits, also one that was asked for earlier. Such a write finds the
    /// claim ending, and goes out once the slot is released, or is refused. A write that is carried out already is
    /// carried out to its end. A release of the claim that it takes the place of is stored before its value goes
    /// out, and a release of its own claim is decided right after.
    ///
    /// # What else it may name
    ///
    /// A claim that a later one took the place of can be ended too, while it is not known whether the later one
    /// is in the slot. It is given as ending. If the later one never landed, the claim is released and not in
    /// force again.
    ///
    /// # When nothing was decided
    ///
    /// The answer is one of the [`ReleaseRefused`] then. A claim that is over when this is decided is
    /// [not open](ReleaseRefused::NotOpen), also when an earlier release has ended it: look it up with
    /// [`claim`](Self::claim). This reads nothing from the disk. Whoever ended the claim is given it, also when it
    /// is over and stored by then.
    pub fn release(
        &self,
        request: ReleaseRequest,
    ) -> impl Future<Output = Result<Claim, ReleaseRefused>> + Send + use<> {
        let (answer, answered) = oneshot::channel();
        let taken = self.releases.try_send(Release { request, answer });
        async move {
            match taken {
                Ok(()) => answered.await.unwrap_or(Err(ReleaseRefused::Stopped)),
                Err(mpsc::error::TrySendError::Full(_)) => Err(ReleaseRefused::TooManyWaiting),
                Err(mpsc::error::TrySendError::Closed(_)) => Err(ReleaseRefused::Stopped),
            }
        }
    }

    /// Takes `length` off what is left of every claim, down to nothing: the boot clock stood still for so
    /// long while the building did not, as when a virtual machine is paused.
    ///
    /// Only a loss that was **confirmed** belongs here. A step of the civil clock is none, and moves no end.
    ///
    /// The new ends are stored like any other change. While the [storage fails](Self::storage_error) they are
    /// only in memory. If the node stops then, it finds the old ends when it starts again in the same run of the
    /// boot clock, and the claims last up to `length` too long. So tell it again after such a start.
    ///
    /// # Errors
    ///
    /// [`Stopped`] when the command path ended. It is taken off when this is `Ok`.
    pub async fn time_was_lost(&self, length: Duration) -> Result<(), Stopped> {
        let (answer, answered) = oneshot::channel();
        let order = Order::TimeWasLost(length, answer);
        self.orders.send(order).await.map_err(|_| Stopped)?;
        answered.await.map_err(|_| Stopped)
    }

    /// The claim with `id`, or `None` when there is none. It waits for no device, and for the disk only when
    /// the claim is over.
    ///
    /// # Errors
    ///
    /// [`LedgerError`] when the ledger cannot be read. A claim that is open is always found.
    pub async fn claim(&self, id: ClaimId) -> Result<Option<Claim>, LedgerError> {
        look_up(Arc::clone(&self.view), id).await
    }

    /// What the command path answers when `request` is asked for again while its claim is open: the claim as it
    /// stands now. That is so when an open claim holds the request's key and was made by the same request, as
    /// [`write`](Self::write) compares them. `None` for every other request, which only `write` decides: one whose
    /// key no open claim holds, and one whose key an open claim holds for another request.
    ///
    /// It is `None` as well once the command path has ended, as after a panic in it. Memory may still show the claim
    /// as open then, but nobody keeps it any more: no end comes at its time, and nothing is released. `write` says
    /// that nothing is known.
    ///
    /// It reads what is in memory and nothing else. It waits for no device and no disk, sends nothing and records
    /// nothing. So a repeat of a request whose device takes long to answer can be told its claim at once. From the
    /// moment the claim is stored until it is over, [`write`](Self::write) would answer from the same claim, only
    /// later, and as the claim stands by then.
    #[must_use]
    pub fn repeat_of_open(&self, request: &WriteRequest) -> Option<Answer> {
        if self.orders.is_closed() {
            return None;
        }
        let holds_the_key = |claim: &Claim| {
            claim.is_open() && claim.key.as_ref().is_some_and(|key| *key == request.key)
        };
        let claim = self.view.find(holds_the_key)?;
        is_same_request(&claim, request).then(|| claim.into())
    }

    /// Every claim that is not over.
    #[must_use]
    pub fn open_claims(&self) -> Vec<Claim> {
        self.view.open_claims()
    }

    /// The claims whose last state the disk does not have, also those that are over or refused. A node that starts
    /// now would take each of them for what it was before. While the disk works a claim is on this list for a moment
    /// only, with each change of it. After the command path has ended nothing on it is stored any more.
    #[must_use]
    pub fn unrecorded_claims(&self) -> Vec<Claim> {
        self.view.unrecorded_claims()
    }

    /// The claims in the ledger that are not over and that the node could not take up at the start, in the order
    /// of their rows. Normally there are none. Each needs a person: the node does not end it, and writes nothing
    /// to its point. One whose `replaces` names a claim that is not there is listed and ends in time
    /// [all the same](UnreadableClaim).
    #[must_use]
    pub fn unreadable_claims(&self) -> Vec<UnreadableClaim> {
        self.view.unreadable_claims().to_vec()
    }

    /// The slots of the node's own levels that hold a value without a claim, and the points of which that is not
    /// known yet.
    #[must_use]
    pub fn orphans(&self) -> Orphans {
        self.view.orphans()
    }

    /// Why the ledger could not store something, until it can again. No new write is taken meanwhile, and
    /// claims end all the same. When the store was only busy, each new write is still tried. When nothing is to be stored, the node looks every half a minute whether the
    /// file is still there.
    #[must_use]
    pub fn storage_error(&self) -> Option<StoreError> {
        self.view.storage_error()
    }
}

/// The claim with `id`. It waits for the disk only when the claim is over.
async fn look_up(view: Arc<View>, id: ClaimId) -> Result<Option<Claim>, LedgerError> {
    let found = spawn_blocking(move || view.claim(id)).await;
    found.unwrap_or_else(|error| Err(LedgerError::Store(StoreError::Sqlite(error.to_string()))))
}

/// Why a claim was not ended. Nothing was decided and nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseRefused {
    /// No open claim that the node can end had this id when the release was decided. [`Commands::claim`] says
    /// whether there is one that is over, or none, or [one that cannot be read](Commands::unreadable_claims).
    NotOpen(ClaimId),
    /// Too many releases wait already. Writes that wait do not count.
    TooManyWaiting,
    /// The command path ended before it answered. The claim may have been ended. Ask again when the node
    /// runs.
    Stopped,
}

impl fmt::Display for ReleaseRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOpen(id) => write!(f, "the node has no open claim {id}"),
            Self::TooManyWaiting => f.write_str("too many releases wait already"),
            Self::Stopped => Stopped.fmt(f),
        }
    }
}

impl Error for ReleaseRefused {}

/// The command path has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped;

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the command path has ended")
    }
}

impl Error for Stopped {}
