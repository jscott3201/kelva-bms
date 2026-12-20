//! The end of every claim when the node stops.
//!
//! While no node runs nobody ends a claim in time, and a device keeps what was written to it for good. So a planned
//! stop releases all of them. It goes through the command path like any other release: the end is decided and on the
//! disk before the device is asked, and a slot that holds another writer's value is left as it is.
//!
//! All are asked for at once and then waited for. A device that is silent would else keep the others from being
//! decided. What is not over in the end is in the ledger as a claim that is ending, and the next start goes on with
//! it.

use std::time::Duration;

use kelva_base::id::{ClaimId, PointId};
use kelva_drivers::contract::{DeviceState, NetworkState, ReadHalf};
use kelva_points::command::{
    Claim, ClaimState, Commands, NotAName, PersonName, ReleaseRefused, ReleaseRequest, Writer,
};
use kelva_points::text::FieldText;
use tokio::time::{sleep, timeout};

/// Who releases the claims, as the ledger keeps it. It knows no other writer than a person with a name yet.
const NAME: &str = "kelva-node";

/// Why, as the ledger keeps it.
const REASON: &str = "The node was stopped";

/// How long claims that are ending are left alone before the node asks for them again. That makes the next try of
/// each due at once, which would else come after a longer wait each time.
const ASK_AGAIN: Duration = Duration::from_secs(1);

/// How often the ledger is looked at meanwhile. It is in memory.
const LOOK: Duration = Duration::from_millis(50);

/// A claim that was not over when the node had stopped.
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

/// Who releases the claims at a stop.
pub(super) fn writer() -> Result<Writer, NotAName> {
    PersonName::new(NAME).map(Writer::PersonAsNamed)
}

/// The command path ended, so nobody releases anything any more.
#[derive(Debug)]
pub(super) struct PathEnded;

/// Releases every claim, and comes back when none is open any more, or when the device cannot be reached. Nobody may
/// ask the command path for a write any more.
///
/// Give it a limit: a device may answer and never let go of a value.
pub(super) async fn release_all(
    commands: &Commands,
    by: &Writer,
    driver: &dyn ReadHalf,
) -> Result<(), PathEnded> {
    ask(commands, by).await?;
    // The command path may still have a write in its line from before the API ended. A release overtakes it, and
    // then it would make a claim that nobody releases. This goes behind it in the same line.
    let line_is_empty = commands.time_was_lost(Duration::ZERO);
    line_is_empty.await.map_err(|_| PathEnded)?;
    loop {
        ask(commands, by).await?;
        if timeout(ASK_AGAIN, until_none_is_open(commands))
            .await
            .is_ok()
            || !may_answer(driver)
        {
            return Ok(());
        }
    }
}

/// Asks for the end of every claim that is open, of all at once, and waits for what the command path says.
async fn ask(commands: &Commands, by: &Writer) -> Result<(), PathEnded> {
    let open = commands.open_claims().into_iter();
    // Each is asked for when this is called, and not first when the answer is waited for.
    let answers = open.map(|claim| {
        commands.release(ReleaseRequest {
            claim: claim.id,
            by: by.clone(),
            reason: Some(FieldText::new(REASON)),
        })
    });
    let answers: Vec<_> = answers.collect();
    for answer in answers {
        match answer.await {
            // More than its line holds are asked for again in the next round.
            Ok(_) | Err(ReleaseRefused::NotOpen(_) | ReleaseRefused::TooManyWaiting) => {}
            Err(ReleaseRefused::Stopped) => return Err(PathEnded),
        }
    }
    Ok(())
}

async fn until_none_is_open(commands: &Commands) {
    while !commands.open_claims().is_empty() {
        sleep(LOOK).await;
    }
}

/// Whether there is any use in waiting. A device that the driver counts as lost has had its try, and one that was
/// replaced gets none.
fn may_answer(driver: &dyn ReadHalf) -> bool {
    let health = driver.health();
    let may_answer = |state| matches!(state, DeviceState::NotAsked | DeviceState::Online);
    health.state != NetworkState::Stopped && health.devices.iter().any(|it| may_answer(it.state))
}
