//! Whether one start of a part may still command.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(feature = "tokio")]
use tokio::sync::Notify;

/// Keeps one start of a part from what it may do no more once it has ended or was given up.
///
/// Whoever starts a part that commands makes one for each start, gives the part the [`Pass`] and keeps this. An abort
/// does not do the same: it acts only where a task waits, so a request that hung for twenty minutes would send its write
/// when it comes free.
///
/// **What is closed stays closed.** The next start of the part has a fence of its own. It is closed as well when it is
/// dropped, because nobody could close it any more. So keep it for as long as the part may act.
#[derive(Debug, Default)]
#[must_use = "the fence is closed when this is dropped"]
pub struct Fence(Arc<Closed>);

/// What a fence shares with its passes: whether it was closed.
#[derive(Debug, Default)]
struct Closed {
    is_closed: AtomicBool,
    /// Wakes those who [wait](Pass::is_over) for that.
    #[cfg(feature = "tokio")]
    closes: Notify,
}

impl Fence {
    /// The side of the part. Every one of them is of the same start.
    #[must_use]
    pub fn pass(&self) -> Pass {
        Pass(Arc::clone(&self.0))
    }

    /// From now on no [`Pass`] of this start is good. A look at the same moment may still find it good, and what was
    /// begun with one goes on to its end. This waits for none of that.
    pub fn close(&self) {
        // Whoever hears from here after this, such as through the line of command authority, finds it closed.
        self.0.is_closed.store(true, Ordering::Release);
        #[cfg(feature = "tokio")]
        self.0.closes.notify_waiters();
    }
}

impl Drop for Fence {
    fn drop(&mut self) {
        self.close();
    }
}

/// The side of a [`Fence`] that a part has, and whoever acts for it looks at. A clone is of the same start. It has no way
/// to close the fence, and none to open it again:
///
/// ```compile_fail,E0599
/// let fence = kelva_base::supervision::Fence::default();
/// fence.pass().close();
/// ```
#[derive(Clone, Debug)]
pub struct Pass(Arc<Closed>);

impl Pass {
    /// Whether the start of the part that this is for may still act. It is one look at memory, and never waits.
    ///
    /// Look when the work begins, and not when it was asked for: what waits meanwhile is what a fence is there for.
    #[must_use]
    pub fn is_good(&self) -> bool {
        !self.0.is_closed.load(Ordering::Acquire)
    }

    /// Waits until this is [good](Self::is_good) no more. It is for what the part has open, and for nobody who only wants to
    /// know whether he may act.
    ///
    /// It is there with the feature `tokio`.
    #[cfg(feature = "tokio")]
    pub async fn is_over(&self) {
        // This hears of every close from here on, so none is missed after the look.
        let closes = self.0.closes.notified();
        if self.is_good() {
            closes.await;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]
mod tests {
    #[cfg(feature = "tokio")]
    use std::time::Duration;

    #[cfg(feature = "tokio")]
    use tokio::time::timeout;

    use super::*;

    #[test]
    fn a_fence_that_is_closed_ends_every_pass_of_its_start_and_none_of_another() {
        let (one, other) = (Fence::default(), Fence::default());
        let (pass, clone, of_the_other) = (one.pass(), one.pass().clone(), other.pass());
        assert!(pass.is_good() && clone.is_good());
        one.close();
        assert!(!pass.is_good() && !clone.is_good());
        // One that is taken after that is of the same start.
        assert!(!one.pass().is_good());
        one.close();
        assert!(!pass.is_good());
        assert!(of_the_other.is_good());
    }

    /// Such as after a start that failed half way, or a node that was dropped.
    #[test]
    fn a_part_that_nobody_can_stop_any_more_may_not_act() {
        let fence = Fence::default();
        let pass = fence.pass();
        drop(fence);
        assert!(!pass.is_good());
    }

    #[cfg(feature = "tokio")]
    #[tokio::test]
    async fn everybody_who_waits_for_the_end_of_a_start_hears_of_it_and_whoever_comes_later_waits_for_nothing()
     {
        let fence = Fence::default();
        let (pass, other) = (fence.pass(), fence.pass());
        let mut waits = tokio::spawn(async move { tokio::join!(pass.is_over(), other.is_over()) });
        let moment = Duration::from_millis(50);
        assert!(timeout(moment, &mut waits).await.is_err());
        let late = fence.pass();
        fence.close();
        waits.await.unwrap();
        late.is_over().await;
    }
}
