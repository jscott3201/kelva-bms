//! What whoever carries out an order says of the calls that it makes for it, so that whoever waits for the order can show
//! that it goes on.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::{Instant, timeout};

use super::{Heartbeat, ROUND};

/// The call that is under way for an order of several calls, such as a write to a device: one read, the write itself and
/// more reads. Each one takes a time that is known before, and nobody can say that of all of them together.
///
/// Whoever makes the calls [begins](Self::begin) each one here. Whoever waits for the end of the order marks its
/// [heartbeat](Heartbeat::while_calling) by them.
///
/// It is one place for everybody who has a clone of it, and it knows of one call at a time: the one that was begun last.
/// So it is for one order at a time. With two at once, a call of the later one hides that a call of the older one hangs.
#[derive(Clone, Debug, Default)]
pub struct Calls(Arc<Mutex<Last>>);

/// The call that was begun last.
#[derive(Debug, Default)]
struct Last {
    /// How many were begun so far.
    begun: u64,
    /// Until when it may take, while it is under way.
    until: Option<Instant>,
}

/// A call that is under way. It has ended when this is dropped.
#[derive(Debug)]
#[must_use = "the call has ended when this is dropped"]
pub struct Call {
    calls: Calls,
    number: u64,
}

impl Calls {
    /// Says that a call begins now, and that it may take `limit`. Take that from the limit which ends the call, and not from
    /// a figure beside it.
    pub fn begin(&self, limit: Duration) -> Call {
        // What is too long for the clock is a day here. No call has a limit that is anywhere near it.
        let until = now() + limit.min(Duration::from_secs(86_400));
        let mut last = self.lock();
        last.begun += 1;
        last.until = Some(until);
        Call {
            calls: self.clone(),
            number: last.begun,
        }
    }

    /// How many calls were begun so far, and whether the last one is under way and inside its limit.
    fn look(&self) -> (u64, bool) {
        let last = self.lock();
        (last.begun, last.until.is_some_and(|until| now() < until))
    }

    fn lock(&self) -> MutexGuard<'_, Last> {
        // A number and a time, each whole after any panic. Nobody waits or calls anything while it has the lock.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        let mut last = self.calls.lock();
        // Another one may have begun since.
        if last.begun == self.number {
            last.until = None;
        }
    }
}

impl Heartbeat {
    /// Waits for `what`, which is the end of an order that `calls` tells of. It marks every [`ROUND`] for which a call was
    /// begun since the last one or is under way inside its limit, and when `what` comes.
    ///
    /// So it goes on for as long as the calls do, however many they are, and it is silent when a call outlives its limit
    /// or when the order hangs between two of them. It never marks because of time alone.
    ///
    /// Everything else is as for [`while_idle`](Self::while_idle).
    ///
    /// # Panics
    ///
    /// Outside of a Tokio runtime with time enabled.
    pub async fn while_calling<Order: Future>(&self, calls: &Calls, what: Order) -> Order::Output {
        let mut what = std::pin::pin!(what);
        let mut seen = None;
        self.mark();
        loop {
            #[cfg(feature = "fault-injection")]
            self.0.faults.stall().await;
            let (begun, is_in_time) = calls.look();
            let is_new = seen.replace(begun).is_some_and(|before| before != begun);
            if is_new || is_in_time {
                self.mark();
            }
            if let Ok(done) = timeout(ROUND, what.as_mut()).await {
                self.mark();
                return done;
            }
        }
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "how long a call has been under way, on the clock that ends it, which is Tokio's"
)]
fn now() -> Instant {
    Instant::now()
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use tokio::time::sleep;

    use super::*;
    use crate::supervision::Pulse;

    const SECOND: Duration = Duration::from_secs(1);

    /// The silence at a look each second in the next `time`, while `heartbeat` waits for `order`.
    async fn silences(
        heartbeat: &Heartbeat,
        calls: &Calls,
        time: Duration,
        order: impl Future<Output = ()>,
    ) -> Vec<Duration> {
        let mut pulse: Pulse = heartbeat.pulse();
        let looks = async {
            let mut seen = Vec::new();
            for _ in 0..time.as_secs() {
                sleep(SECOND).await;
                seen.push(pulse.look(SECOND));
            }
            seen
        };
        tokio::select! {
            () = heartbeat.while_calling(calls, order) => panic!("the order never ends"),
            seen = looks => seen,
        }
    }

    /// When a silence of `length` was first seen, in seconds.
    fn first(silences: &[Duration], length: Duration) -> Option<u64> {
        let mut seen = (1..).zip(silences);
        seen.find(|(_, silence)| **silence >= length)
            .map(|(at, _)| at)
    }

    /// Two hundred calls of just under their limit, which is far longer than the time after which a part counts as
    /// hanging.
    #[tokio::test(start_paused = true)]
    async fn an_order_of_many_calls_leaves_no_silence_for_as_long_as_each_keeps_to_its_limit() {
        for takes in [1, 1_500, 14_999] {
            let (heartbeat, calls) = (Heartbeat::default(), Calls::default());
            let order = async {
                for _ in 0..200 {
                    let _call = calls.begin(15 * SECOND);
                    sleep(Duration::from_millis(takes)).await;
                }
                pending().await
            };
            let time = Duration::from_millis(takes * 200);
            let seen = silences(&heartbeat, &calls, time, order).await;
            let longest = seen.into_iter().max().unwrap_or_default();
            assert!(longest <= 2 * ROUND, "{longest:?} at {takes}");
        }
    }

    /// A device that answers at once. No call is ever under way when a round comes, and the order goes on all the same.
    #[tokio::test(start_paused = true)]
    async fn calls_that_begin_and_end_between_two_rounds_leave_no_silence() {
        let (heartbeat, calls) = (Heartbeat::default(), Calls::default());
        let order = async {
            loop {
                sleep(ROUND / 4).await;
                drop(calls.begin(15 * SECOND));
                sleep(ROUND / 4 * 3).await;
            }
        };
        let seen = silences(&heartbeat, &calls, 60 * SECOND, order).await;
        assert!(seen.iter().all(|silence| *silence <= ROUND), "{seen:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_that_outlives_its_limit_is_silent_from_there_on() {
        for limit in [1, 9, 15, 600] {
            let (heartbeat, calls) = (Heartbeat::default(), Calls::default());
            let order = async {
                let _call = calls.begin(limit * SECOND);
                pending().await
            };
            let seen = silences(&heartbeat, &calls, (limit + 12) * SECOND, order).await;
            // The mark for the begin of a call comes with the next round, which may be after a limit shorter than that.
            let limit = u64::from(limit).max(ROUND.as_secs());
            let at = first(&seen, 10 * SECOND).unwrap();
            assert!((limit + 8..=limit + 11).contains(&at), "{at} with {limit}");
        }
    }

    /// Nothing is under way then, so nothing says that the order goes on. An order that has not made a call yet is the same.
    #[tokio::test(start_paused = true)]
    async fn an_order_that_hangs_beside_its_calls_is_silent_at_once() {
        for calls_before in [0, 1, 7] {
            let (heartbeat, calls) = (Heartbeat::default(), Calls::default());
            let order = async {
                for _ in 0..calls_before {
                    let _call = calls.begin(60 * SECOND);
                    sleep(3 * SECOND).await;
                }
                pending().await
            };
            let seen = silences(&heartbeat, &calls, 40 * SECOND, order).await;
            let at = first(&seen, 10 * SECOND).unwrap();
            let hangs = calls_before * 3;
            assert!((hangs + 9..=hangs + 12).contains(&at), "{at} after {hangs}");
        }
    }

    /// How long a part was silent before it waits for an order is not the order's silence, and what comes after it is not
    /// either. No call is made here, so nothing else marks.
    #[tokio::test(start_paused = true)]
    async fn an_order_marks_when_the_wait_for_it_begins_and_when_it_ends() {
        let (heartbeat, calls) = (Heartbeat::default(), Calls::default());
        let mut pulse = heartbeat.pulse();
        assert_eq!(pulse.look(8 * SECOND), 8 * SECOND);
        let mut order = std::pin::pin!(heartbeat.while_calling(&calls, sleep(5 * SECOND)));
        assert!(timeout(SECOND, order.as_mut()).await.is_err());
        assert_eq!(pulse.look(SECOND), Duration::ZERO);
        assert!(timeout(3 * SECOND, order.as_mut()).await.is_err());
        assert_eq!(pulse.look(3 * SECOND), 3 * SECOND);
        order.await;
        assert_eq!(pulse.look(SECOND), Duration::ZERO);
    }

    /// One order was given up and its task still runs, when the next one begins its first call.
    #[tokio::test(start_paused = true)]
    async fn the_end_of_an_older_call_ends_no_later_one() {
        let calls = Calls::default();
        let older = calls.begin(SECOND);
        let later = calls.begin(5 * SECOND);
        drop(older);
        assert_eq!(calls.look(), (2, true));
        sleep(5 * SECOND).await;
        assert_eq!(calls.look(), (2, false));
        drop(later);
        assert_eq!(calls.look(), (2, false));
        drop(calls.begin(Duration::MAX));
        assert_eq!(calls.look(), (3, false));
    }
}
