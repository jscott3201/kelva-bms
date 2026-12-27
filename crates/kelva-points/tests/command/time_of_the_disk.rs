//! How long each call to the disk takes, and which ends are stored before their release. The link looks at that for each
//! release that leaves the node.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use kelva_base::clock::SimulatedClock;
use kelva_points::command::{AskedEnd, ClaimState, EndCause, Outcome};
use tokio::runtime::Builder;

use crate::many_claims::Selectors;
use crate::support::{MINUTE, SECOND, Site, id, lasting, set, turn};

/// How long each call to the disk takes on the clock of the node.
#[derive(Clone, Default)]
struct Calls(Arc<Mutex<Option<(SimulatedClock, Duration)>>>);

impl Calls {
    fn take(&self, site: &Site, time: Duration) {
        *self.0.lock().unwrap() = Some((site.clock.clone(), time));
    }

    /// Runs `test`. Each call has a new thread here, and the time passes when that begins.
    fn run<T: Future<Output = ()>>(test: impl FnOnce(Self) -> T) {
        let calls = Self::default();
        let begun = calls.clone();
        let runtime = Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .thread_keep_alive(Duration::ZERO)
            .on_thread_start(move || {
                if let Some((clock, time)) = &*begun.0.lock().unwrap() {
                    clock.advance(*time);
                }
            })
            .build();
        runtime.unwrap().block_on(test(calls));
    }
}

/// All of the changes take more than a second together, and none of them long.
#[test]
fn a_release_in_the_middle_of_many_ends_is_stored_first_while_each_change_is_quick() {
    Calls::run(async |calls: Calls| {
        let selectors = Selectors::new(40).await;
        let (site, node) = (&selectors.site, selectors.start_node().await);
        let end = site.date() + 5 * MINUTE;
        for number in 2..=40 {
            let end = if number == 40 {
                AskedEnd::Default
            } else {
                AskedEnd::At(end)
            };
            selectors.choose(&node, number, end).await;
        }
        calls.take(site, SECOND / 25);
        site.pass(end.duration_since(site.date()).unwrap()).await;
        site.pass_until(SECOND / 20, || site.sent().1 >= 30).await;
        let mut claims = node.commands.open_claims().into_iter();
        let claim = claims.find(|claim| claim.point == id(40)).unwrap().id;
        let ended = site.finish(node.release(claim)).await.unwrap();
        assert!(ended.is_recorded);
        assert!(site.sent().1 < 38, "{:?}", site.sent());
        node.crash(site).await;

        let node = selectors.start_node().await;
        let state = site.look_up(&node, claim).await.state;
        assert_eq!(state, ClaimState::Over(EndCause::Released));
        assert_eq!(node.commands.unrecorded_claims(), []);
    });
}

#[test]
fn a_release_is_stored_first_however_long_the_writes_before_it_have_waited_for_the_disk() {
    Calls::run(async |calls: Calls| {
        let (site, node) = Site::with_node().await;
        let claim = site.claim(&node, set("a", 21.0)).await.id;
        calls.take(&site, SECOND);
        let written = site.write(&node, turn("b", true)).await;
        assert_eq!(written.outcome, Outcome::Applied);
        calls.take(&site, Duration::ZERO);
        let ended = site.release(&node, claim).await.unwrap();
        assert!(ended.is_recorded);
    });
}

/// The end is due when the write has its answer, and has waited as long as that for the disk.
#[test]
fn an_end_that_falls_due_while_a_write_waits_for_the_disk_does_not_wait_again() {
    Calls::run(async |calls: Calls| {
        let (site, node) = Site::with_node().await;
        let claim = site.claim(&node, lasting(MINUTE, set("a", 21.0))).await;
        site.pass(site.left(&claim, "first") - SECOND).await;
        calls.take(&site, SECOND);
        site.wire.storage_fails(true);
        site.write(&node, turn("b", true)).await;
        site.pass_until(SECOND / 20, || site.sent().1 == 1).await;
        assert_eq!(site.rows()[0][1], "applied");
    });
}
