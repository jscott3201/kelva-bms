//! Who may ask the device now, and who comes after.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

/// The line of everybody who wants something from the device: first come, first served.
///
/// **Whoever writes is alone.** A read keeps its place from before its request until the board has taken
/// what came of it. A write or a release keeps it from before the slot is read until it was read back. So
/// between the two reads of a slot the node itself asks the device nothing else, and no write goes out while
/// an answer that tells of another device is on its way to the board. It also waits for nothing then: the
/// stack sends one request at a time to a device, and the only request is its own.
///
/// Reads that follow each other go beside each other, as the stack lets them. Whoever comes after a write
/// waits behind it, and a write waits for those before it and for nobody who comes later. Each of them
/// makes one call with that place, so a write waits for one call of the regular reads at most and never for
/// a round of them.
///
/// The place is taken at the call and not when a task gets to it. Two orders that are given one after the
/// other are so carried out in that order.
#[derive(Default)]
pub(in crate::bacnet) struct Line(Arc<Mutex<Queue>>);

/// Whether somebody stands beside others or alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::bacnet) enum Wants {
    /// It changes nothing.
    ToRead,
    /// It writes, or closes the link. Nobody else asks the device meanwhile.
    ToBeAlone,
}

#[derive(Default)]
struct Queue {
    /// The number of the place that was given last.
    last: u64,
    places: VecDeque<Standing>,
}

struct Standing {
    number: u64,
    wants: Wants,
    /// Told when it may be its turn.
    moved: Arc<Notify>,
}

impl Queue {
    /// Those whose turn it is: the first, and if it reads, every other that reads up to the first that
    /// does not.
    fn whose_turn(&self) -> impl Iterator<Item = &Standing> {
        let readers = self.places.iter();
        let readers = readers.take_while(|one| one.wants == Wants::ToRead);
        let alone = self.places.front();
        readers.chain(alone.filter(|one| one.wants == Wants::ToBeAlone))
    }
}

impl Line {
    /// Takes the next place, at once.
    pub(in crate::bacnet) fn stand(&self, wants: Wants) -> InLine {
        let moved = Arc::new(Notify::new());
        let mut queue = lock(&self.0);
        queue.last += 1;
        let number = queue.last;
        queue.places.push_back(Standing {
            number,
            wants,
            moved: Arc::clone(&moved),
        });
        drop(queue);
        InLine {
            queue: Arc::clone(&self.0),
            number,
            moved,
        }
    }
}

/// A place in the line. Dropping it gives it up, whether its turn has come or not.
pub(in crate::bacnet) struct InLine {
    queue: Arc<Mutex<Queue>>,
    number: u64,
    moved: Arc<Notify>,
}

impl InLine {
    /// Waits until it is the turn of this place. It stays so until the place is given up.
    pub(in crate::bacnet) async fn turn(&self) {
        while !self.is_next() {
            self.moved.notified().await;
        }
    }

    fn is_next(&self) -> bool {
        let queue = lock(&self.queue);
        queue.whose_turn().any(|one| one.number == self.number)
    }
}

impl Drop for InLine {
    fn drop(&mut self) {
        let mut queue = lock(&self.queue);
        queue.places.retain(|one| one.number != self.number);
        queue.whose_turn().for_each(|one| one.moved.notify_one());
    }
}

fn lock(queue: &Mutex<Queue>) -> MutexGuard<'_, Queue> {
    // No code that can panic runs between two changes that belong together.
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::pin::{Pin, pin};
    use std::task::{Context, Poll, Waker};

    use proptest::prelude::*;

    use super::*;

    /// What happens to the line.
    #[derive(Clone, Debug)]
    enum Step {
        Comes(Wants),
        /// The one that stands at this place, counted from the front and round again, goes.
        Goes(usize),
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            2 => Just(Step::Comes(Wants::ToRead)),
            1 => Just(Step::Comes(Wants::ToBeAlone)),
            2 => any::<usize>().prop_map(Step::Goes),
        ]
    }

    type Waiting = Pin<Box<dyn Future<Output = InLine>>>;

    /// One in the model: what it wants, and either its wait or the place whose turn came.
    struct One {
        wants: Wants,
        waits: Option<Waiting>,
        has: Option<InLine>,
    }

    impl One {
        /// Lets it see whether its turn has come.
        fn looks(&mut self) {
            let mut context = Context::from_waker(Waker::noop());
            if let Some(waits) = &mut self.waits
                && let Poll::Ready(place) = waits.as_mut().poll(&mut context)
            {
                self.waits = None;
                self.has = Some(place);
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        #[test]
        fn whoever_wants_to_be_alone_is_and_everybody_gets_a_turn_in_the_order_of_coming(
            steps in prop::collection::vec(step(), 1..60),
        ) {
            let line = Line::default();
            let mut all: Vec<One> = Vec::new();
            for step in steps {
                match step {
                    Step::Comes(wants) => {
                        let place = line.stand(wants);
                        let waits: Waiting = Box::pin(async move {
                            place.turn().await;
                            place
                        });
                        all.push(One { wants, waits: Some(waits), has: None });
                    }
                    Step::Goes(at) if !all.is_empty() => drop(all.remove(at % all.len())),
                    Step::Goes(_) => {}
                }
                all.iter_mut().for_each(One::looks);
                // By the rule, and not by the code: the first has its turn, and a reader has if only
                // readers stand before it.
                for (at, one) in all.iter().enumerate() {
                    let before = all[..at].iter().all(|one| one.wants == Wants::ToRead);
                    let expected = at == 0 || (before && one.wants == Wants::ToRead);
                    prop_assert_eq!(one.has.is_some(), expected, "{} of {}", at, all.len());
                }
            }
        }
    }

    #[tokio::test]
    async fn one_that_waits_is_woken_when_the_one_before_it_leaves() {
        let line = Line::default();
        let first = line.stand(Wants::ToBeAlone);
        first.turn().await;
        let second = line.stand(Wants::ToRead);
        let third = line.stand(Wants::ToRead);
        let mut waits = pin!(async { tokio::join!(second.turn(), third.turn()) });
        tokio::select! {
            biased;
            _ = &mut waits => panic!("nobody left"),
            () = tokio::task::yield_now() => {}
        }
        drop(first);
        waits.await;
    }
}
