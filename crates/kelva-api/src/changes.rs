//! Writing a point and letting it go, on the way between a caller and the [command path](kelva_points::command).
//!
//! Whether a write is allowed, whether it is sent and what came of it is for the command path to say. Here is
//! only what keeps callers from each other and from the disk:
//!
//! - **So many commands in a minute.** The ledger keeps every request for good, also a refused one. A program
//!   that asks without end would fill the disk, and then nobody could write. What is over the limit is refused
//!   without asking the ledger.
//! - **One command at a time.** Commands wait for their turn here and not in the command path. So one whose
//!   caller is gone by then is never carried out, and the answer to a release waits for few of them at the device.
//! - **A few commands that wait.** Each holds a connection. If all could wait, no connection would be left for a
//!   release.
//!
//! A release counts for no limit, and waits here only while the line of the command path is full. The command path
//! decides every one before it asks a device for anything new.
//!
//! A repeat of a command whose claim is open counts for no limit either, and waits for nothing while the node runs:
//! the command path [says](Commands::repeat_of_open) from memory what it would answer to it, so the caller gets the
//! claim even while a slow device holds the turn. Only the same request under the same key is answered so. Any other
//! goes the way of every command, and the command path decides it. So does every repeat once the node stops: its
//! claims are released a moment later, and what they say now would not hold.
//!
//! A caller that hangs up takes nothing back that the command path has. One that still waits here for its turn
//! does, and so does one that waits when the node stops: the ledger never hears of it.

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use kelva_base::clock::{BootId, Clock, MonotonicTime};
use kelva_base::id::ClaimId;
use kelva_points::command::{
    Answer, Claim, ClaimState, Commands, Outcome, Refusal, ReleaseRefused, ReleaseRequest, Sent,
    WriteRequest,
};
use tokio::sync::{Semaphore, watch};
use tokio::time::{sleep, timeout};

use crate::answer::claim::ClaimAnswer;
use crate::limits::Limits;
use crate::problem::{Code, Key, Problem};

const MINUTE: Duration = Duration::from_secs(60);

/// How long a release waits before it asks again for a place in a full line. The command path empties the line
/// before each call to a device.
const ASK_AGAIN: Duration = Duration::from_millis(50);

/// What a repeat is told of a write that an earlier claim was in the way of.
const FIRST_ANSWER: &str = "this is the answer to the first request with this key. An earlier claim on the point had not ended then. A new key asks again";

/// What every request that writes, releases or reads a claim goes through.
#[derive(Debug)]
pub(crate) struct Changes {
    commands: Commands,
    /// The run of the boot clock, which the ends of the claims are told by.
    boot: BootId,
    clock: Clock,
    /// The commands that the command path was given in the last minute.
    count: Mutex<Count>,
    /// The places of the commands that wait for their turn.
    places: Semaphore,
    /// The turn of the one command that the command path has.
    turn: Arc<Semaphore>,
    /// The turn of the one question to the ledger on the disk. One that hangs holds one thread, and not one for
    /// each request.
    reading: Arc<Semaphore>,
    limits: Limits,
    stopping: watch::Receiver<bool>,
}

impl Changes {
    pub(crate) fn new(
        commands: Commands,
        boot: BootId,
        commands_per_minute: NonZeroU32,
        clock: Clock,
        limits: Limits,
        stopping: watch::Receiver<bool>,
    ) -> Self {
        Self {
            commands,
            boot,
            clock,
            count: Mutex::new(Count {
                most: usize::try_from(commands_per_minute.get()).unwrap_or(usize::MAX),
                taken: VecDeque::new(),
            }),
            places: Semaphore::new(limits.waiting_commands),
            turn: Arc::new(Semaphore::new(1)),
            reading: Arc::new(Semaphore::new(1)),
            limits,
            stopping,
        }
    }

    /// Writes one value, and gives the claim of it when it is in force.
    ///
    /// # Errors
    ///
    /// When it was refused, when it failed, and when nobody can say. These three are never mixed up.
    pub(crate) async fn write(&self, request: WriteRequest) -> Result<ClaimAnswer, Problem> {
        // It was taken before, and nothing of it is sent again. Not while the node stops: the claim is released a
        // moment later, so its end and its state would not hold. The repeat is refused then as any command is.
        let is_stopping = *self.stopping.borrow();
        if !is_stopping && let Some(answer) = self.commands.repeat_of_open(&request) {
            return self.tell(answer, self.clock.now().monotonic());
        }
        self.has_room(Count::wait)?;
        let Ok(place) = self.places.try_acquire() else {
            return Err(not_asked("Too many commands wait already"));
        };
        let mut stopping = self.stopping.clone();
        let turn = Arc::clone(&self.turn).acquire_owned();
        let turn = tokio::select! {
            biased;
            _ = stopping.wait_for(|is_stopping| *is_stopping) => {
                return Err(not_asked("The node stops"));
            }
            turn = timeout(self.limits.turn_time, turn) => turn,
        };
        let Ok(Ok(turn)) = turn else {
            return Err(not_asked("A command before this one takes long"));
        };
        drop(place);
        // Others had their turn since.
        self.has_room(Count::take)?;
        let asked = self.clock.now().monotonic();
        // It is taken here. From now on nothing that this caller does changes what becomes of it.
        let answer = self.commands.write(request);
        let last_word = self.last_word();
        // The turn is over when the command path is done, also when the caller is gone by then.
        let carried_out = tokio::spawn(async move {
            let answer = tokio::select! {
                answer = answer => Some(answer),
                () = last_word => None,
            };
            drop(turn);
            answer
        });
        match self.in_time(carried_out).await {
            Some(Ok(Some(answer))) => self.tell(answer, asked),
            _ => Err(Problem::outcome_unknown(
                "The node took the command, and did not hear in time what came of it. It may be in force, or come into force. Ask again with the same key: nothing is written twice.",
                Sent::Unknown,
                None,
            )),
        }
    }

    /// Ends a claim, or finds that it has ended. The end is decided when this gives the claim, which may not be over
    /// yet.
    ///
    /// # Errors
    ///
    /// When there is no such claim, and when nobody can say whether it ends.
    pub(crate) async fn release(&self, request: ReleaseRequest) -> Result<ClaimAnswer, Problem> {
        let id = request.claim;
        let released = async {
            loop {
                match self.commands.release(request.clone()).await {
                    // It has no place in the line yet, so it is asked for once in the end.
                    Err(ReleaseRefused::TooManyWaiting) => sleep(ASK_AGAIN).await,
                    released => break released,
                }
            }
        };
        let found = match self.in_time(released).await {
            Some(Ok(claim)) => return Ok(self.show(&claim)),
            // Nothing goes on with a claim that is ending, so only one that is over is an answer.
            Some(Err(ReleaseRefused::Stopped)) => {
                return match self.look_up_soon(id).await {
                    Ok(Some(claim)) if matches!(claim.state, ClaimState::Over(_)) => {
                        Ok(self.show(&claim))
                    }
                    _ => Err(Problem::command_path_ended()),
                };
            }
            // It may be over, unreadable or not there.
            Some(Err(ReleaseRefused::NotOpen(_) | ReleaseRefused::TooManyWaiting)) => {
                Some(self.look_up(id).await?)
            }
            // It may be decided all the same.
            None => self.look_up_soon(id).await?,
        };
        if let Some(claim) = found
            && (has_an_end(&claim) || claim.state == ClaimState::Refused)
        {
            return Ok(self.show(&claim));
        }
        Err(Problem::outcome_unknown(
            "The node did not decide in time that the claim ends, and may still do so. Ask again: a claim can be released as often as you like.",
            Sent::Unknown,
            None,
        ))
    }

    /// The claim with this id, as it stands now.
    ///
    /// # Errors
    ///
    /// When there is none, and when the ledger cannot be read. A claim that is not over is always found.
    pub(crate) async fn claim(&self, id: ClaimId) -> Result<ClaimAnswer, Problem> {
        let claim = self.look_up(id).await?;
        Ok(self.show(&claim))
    }

    /// Looks a claim up, if that does not take long: a node that stops has no time to wait for the disk. `None` when
    /// it does.
    async fn look_up_soon(&self, id: ClaimId) -> Result<Option<Claim>, Problem> {
        let found = timeout(self.limits.stop_time / 4, self.look_up(id)).await;
        found.ok().transpose()
    }

    async fn look_up(&self, id: ClaimId) -> Result<Claim, Problem> {
        // These are in memory, and wait for nothing.
        let open = self.commands.open_claims().into_iter();
        if let Some(claim) = { open }.find(|claim| claim.id == id) {
            return Ok(claim);
        }
        let (commands, reading) = (self.commands.clone(), Arc::clone(&self.reading));
        let found = async move {
            let turn = reading.acquire_owned().await;
            let found = tokio::spawn(async move {
                let found = commands.claim(id).await;
                drop(turn);
                found
            });
            found.await
        };
        match timeout(self.limits.store_time, found).await {
            Ok(Ok(Ok(Some(claim)))) => Ok(claim),
            Ok(Ok(Ok(None))) => Err(Problem::new(
                Code::UnknownClaim,
                "The id has the right form, and no claim has it.",
            )),
            Ok(Ok(Err(error))) => Err(Problem::ledger(&error)),
            Ok(Err(_)) | Err(_) => Err(Problem::new(
                Code::ClaimsUnavailable,
                "The ledger did not answer in time. A claim that is not over can be read and released all the same.",
            )),
        }
    }

    /// Takes the turn of the question to the disk and keeps it, as one does that hangs.
    #[cfg(test)]
    pub(crate) async fn hang(&self) -> tokio::sync::OwnedSemaphorePermit {
        let turn = Arc::clone(&self.reading).acquire_owned();
        turn.await.unwrap_or_else(|closed| panic!("{closed}"))
    }

    /// Waits until the API asks the command path and the ledger for nothing.
    pub(crate) async fn is_free(&self) {
        let _ = self.turn.acquire().await;
        let _ = self.reading.acquire().await;
    }

    /// Asks the count how long the next command has to wait.
    ///
    /// # Errors
    ///
    /// When it has to wait at all.
    fn has_room(
        &self,
        ask: impl FnOnce(&mut Count, MonotonicTime) -> Option<Duration>,
    ) -> Result<(), Problem> {
        let now = self.clock.now().monotonic();
        // Nothing under the lock can panic halfway.
        let mut count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(wait) = ask(&mut count, now) else {
            return Ok(());
        };
        let why = format!(
            "The node takes {} commands in a minute, from all callers together",
            count.most
        );
        Err(Problem::too_many_commands(&why, wait))
    }

    /// Gives what `work` gives, unless that takes too long or the node stops.
    async fn in_time<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            done = work => Some(done),
            () = sleep(self.limits.change_time) => None,
            () = self.last_word() => None,
        }
    }

    /// Ends when the node stops and it is time to tell callers that nothing more is known, or when the API is gone.
    fn last_word(&self) -> impl Future<Output = ()> + Send + use<> {
        let mut stopping = self.stopping.clone();
        let wait = self.limits.stop_time / 2;
        async move {
            let is_gone = { stopping.wait_for(|is_stopping| *is_stopping).await }.is_err();
            if !is_gone {
                sleep(wait).await;
            }
        }
    }

    /// What the command path says of a command that it was given at `asked`.
    fn tell(&self, answer: Answer, asked: MonotonicTime) -> Result<ClaimAnswer, Problem> {
        let Answer {
            outcome,
            sent,
            claim,
        } = answer;
        let shown = claim.as_ref().map(|claim| self.show(claim));
        match (outcome, shown) {
            (Outcome::Applied | Outcome::Shadowed { .. }, Some(shown)) => Ok(shown),
            (Outcome::Refused(mut why), shown) => {
                let is_from_before = claim.as_ref().is_some_and(|claim| {
                    claim.made.boot != self.boot || claim.made.on_boot_clock < asked
                });
                if why.rule == Refusal::EarlierClaimOpen && is_from_before {
                    // The text may name a wait. Nobody knows how much of it is left.
                    FIRST_ANSWER.clone_into(&mut why.text);
                }
                let key = match why.rule {
                    _ if claim.as_ref().is_some_and(|claim| claim.key.is_some()) => Key::Kept,
                    Refusal::KeyOfAnotherRequest | Refusal::EarlierClaimUnreadable => Key::Another,
                    _ => Key::Free,
                };
                let wait = match why.rule {
                    // Without a time the device has to answer first, and nobody knows when it does.
                    Refusal::EarlierClaimOpen => why.try_again_in.map(|wait| wait.as_secs()),
                    // The ledger leaves a disk alone for up to a minute after it has failed. A store that was only busy
                    // has a time of its own.
                    Refusal::StorageFailed => Some(why.try_again_in.unwrap_or(MINUTE).as_secs()),
                    // A part that has ended is started again after a second at the earliest.
                    Refusal::StorageNotKnown | Refusal::TooManyWaiting | Refusal::PartEnded => {
                        Some(1)
                    }
                    _ => None,
                };
                Err(Problem::refused(&why, shown, key, wait))
            }
            (Outcome::Failed(why), shown) => Err(Problem::failed(&why, sent, shown)),
            (_, shown @ Some(_)) => {
                let detail = if claim.as_ref().is_some_and(has_an_end) {
                    "The write went out or may have, and the device did not say what came of it. The claim has been ended since, and `state` says how far that is. Read the claim until it is over."
                } else {
                    "The write went out or may have, and the device did not say what came of it. It counts as in force. Read the claim until its outcome is known."
                };
                Err(Problem::outcome_unknown(detail, sent, shown))
            }
            (_, None) => Err(Problem::command_path_ended()),
        }
    }

    fn show(&self, claim: &Claim) -> ClaimAnswer {
        ClaimAnswer::new(claim, &self.boot, self.clock.now().monotonic())
    }
}

/// The commands of the last minute.
#[derive(Debug)]
struct Count {
    most: usize,
    /// When each was handed on, the oldest first.
    taken: VecDeque<MonotonicTime>,
}

impl Count {
    /// How long the next one has to wait at `now`. `None` when it need not.
    fn wait(&mut self, now: MonotonicTime) -> Option<Duration> {
        let left = |taken: &MonotonicTime| taken.saturating_add(MINUTE).checked_duration_since(now);
        let is_past = |taken: &mut MonotonicTime| left(taken).is_none_or(|left| left.is_zero());
        while self.taken.pop_front_if(is_past).is_some() {}
        let is_full = self.taken.len() >= self.most;
        self.taken.front().and_then(left).filter(|_| is_full)
    }

    /// The same, and counts it when it need not wait.
    fn take(&mut self, now: MonotonicTime) -> Option<Duration> {
        let wait = self.wait(now);
        if wait.is_none() {
            self.taken.push_back(now);
        }
        wait
    }
}

/// A command that did not get its turn. The next one may.
fn not_asked(why: &str) -> Problem {
    Problem::too_many_commands(why, Duration::ZERO)
}

/// Whether the end of a claim is decided, or behind it.
fn has_an_end(claim: &Claim) -> bool {
    matches!(claim.state, ClaimState::Ending { .. } | ClaimState::Over(_))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_minute_has_more_commands_than_it_may_wherever_it_begins() {
        let at = |seconds: u64| MonotonicTime::from_origin(Duration::from_secs(seconds));
        let mut count = Count {
            most: 3,
            taken: VecDeque::new(),
        };
        for (now, wait) in [
            (0, None),
            (20, None),
            (50, None),
            (59, Some(1)),
            (60, None),
            (61, Some(19)),
            (79, Some(1)),
            (80, None),
            (80, Some(30)),
            (110, None),
            (1000, None),
        ] {
            let expected = wait.map(Duration::from_secs);
            assert_eq!(count.wait(at(now)), expected, "{now}");
            assert_eq!(count.take(at(now)), expected, "{now}");
            assert!(count.taken.len() <= 3);
        }
        assert_eq!(count.taken.len(), 1);
    }
}
