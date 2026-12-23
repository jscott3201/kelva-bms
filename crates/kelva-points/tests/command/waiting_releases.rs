//! Releases that wait behind a device: when their end is decided, when they are answered, and how they stand
//! beside the writes that wait.
//!
//! [`Wire::asks_anew`](crate::wire::Wire::asks_anew) looks at each call to the device, in every test here and
//! elsewhere: the end of each claim that somebody has asked to release is in the ledger by then.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use kelva_base::id::{ClaimId, PointId};
use kelva_points::command::{
    Answer, AskedEnd, Claim, ClaimState, EndCause, Outcome, ReleaseRefused,
};
use tokio::runtime::Builder;
use tokio::task::{JoinHandle, spawn_blocking, yield_now};

use crate::many_claims::Selectors;
use crate::support::{FAN, Halt, MINUTE, Node, SECOND, Site, boot, end_of, id, lasting, set, turn};

const ENDING: ClaimState = ClaimState::Ending {
    is_abandoned: false,
};
const RELEASED: ClaimState = ClaimState::Over(EndCause::Released);

/// The longest that one call to a silent device takes: a regular read of the driver may have the line, and then it
/// waits for its own answer.
const ONE_CALL: Duration = Duration::from_secs(7);

/// The longest that a test waits on the clock of the machine for something that takes no time on the clock of the node.
const LONGEST: Duration = Duration::from_secs(20);

type Asked = JoinHandle<Result<Claim, ReleaseRefused>>;

/// As many claims as `count` in force on one device, for an hour.
async fn in_force(count: u8) -> (Selectors, Node, Vec<ClaimId>) {
    let selectors = Selectors::new(count + 1).await;
    let node = selectors.start_node().await;
    for number in 2..=count + 1 {
        let end = AskedEnd::After(60 * MINUTE);
        selectors.choose(&node, number, end).await;
    }
    let mut open = node.commands.open_claims();
    open.sort_by_key(|claim| claim.point);
    let claims = open.iter().map(|claim| claim.id).collect();
    (selectors, node, claims)
}

fn release(node: &Node, claim: ClaimId) -> Asked {
    tokio::spawn(node.release(claim))
}

/// How long it takes until `is_so`.
async fn time_until(site: &Site, is_so: impl Fn() -> bool) -> Duration {
    let asked = site.now();
    site.pass_until(SECOND / 20, is_so).await;
    site.now().checked_duration_since(asked).unwrap()
}

/// Runs `test` on the paused clock, with one thread for everything that may block. The node asks the disk there, one call
/// after the other, so a [`BusyDisk`] can keep all of them waiting.
fn with_one_thread_for_the_disk(test: impl Future<Output = ()>) {
    let runtime = Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .max_blocking_threads(1)
        .build();
    runtime.unwrap().block_on(test);
}

/// The disk while a test keeps it busy, in [`with_one_thread_for_the_disk`]. A call that the node makes has no answer until
/// this is dropped, however fast the disk is, and no time passes by itself meanwhile.
///
/// It keeps the thread of the calls and not a lock of the store. The node waits less than a second for a lock, and goes on
/// without the disk then.
struct BusyDisk {
    /// Whether every call from before this has its answer.
    has_begun: Arc<AtomicBool>,
    _until_dropped: Sender<()>,
}

impl BusyDisk {
    fn new() -> Self {
        let has_begun = Arc::new(AtomicBool::new(false));
        let begins = Arc::clone(&has_begun);
        let (until_dropped, held) = channel();
        spawn_blocking(move || {
            begins.store(true, Ordering::Relaxed);
            let _ = held.recv_timeout(LONGEST);
        });
        Self {
            has_begun,
            _until_dropped: until_dropped,
        }
    }

    /// The first claim that `is_it`, as soon as there is one. The disk answers one call after the other until then, and the
    /// call that the node makes next waits.
    async fn the_claim_that(&mut self, node: &Node, is_it: impl Fn(&Claim) -> bool) -> Claim {
        let began = Instant::now();
        loop {
            let open = node.commands.open_claims().into_iter();
            if let Some(claim) = open.into_iter().find(&is_it) {
                return claim;
            }
            assert!(began.elapsed() < LONGEST, "it never comes");
            if self.has_begun.load(Ordering::Relaxed) {
                // This lets the call go that the node has made. The next one comes behind the new one.
                *self = Self::new();
            }
            yield_now().await;
        }
    }
}

/// How often the node has tried to release the claim on `point`.
fn tries(node: &Node, point: PointId) -> u32 {
    let open = node.commands.open_claims().into_iter();
    let claim = open.into_iter().find(|claim| claim.point == point);
    claim.unwrap().release_tries
}

#[tokio::test(start_paused = true)]
async fn however_many_wait_a_release_is_stored_after_one_call_and_holds_after_a_restart() {
    let (selectors, node, claims) = in_force(3).await;
    let site = &selectors.site;
    let [first, second, third] = claims[..] else {
        panic!("{claims:?}");
    };
    site.device.stop_answering();
    let running = release(&node, first);
    site.pass(SECOND / 10).await;
    let unknown = ClaimId::mint(site.date(), [9; 10]).unwrap();
    let before: Vec<_> = (0..20)
        .flat_map(|_| [release(&node, first), release(&node, unknown)])
        .collect();
    let writes: Vec<_> = (0..64)
        .map(|number| tokio::spawn(node.commands.write(set(&format!("key-{number}"), 21.0))))
        .collect();
    let last = [release(&node, second), release(&node, third)];
    let took = time_until(site, || last[1].is_finished()).await;
    assert!(took <= ONE_CALL, "{took:?}");
    let ending = running.await.unwrap().unwrap();
    assert_eq!((ending.state, ending.release_tries), (ENDING, 1));
    assert!(writes.iter().all(|write| !write.is_finished()));
    for (number, answer) in before.into_iter().enumerate() {
        let answer = answer.await.unwrap();
        if number % 2 == 0 {
            assert_eq!(answer.unwrap().state, ENDING);
        } else {
            assert_eq!(answer, Err(ReleaseRefused::NotOpen(unknown)));
        }
    }
    let [second_answer, third_answer] = last;
    let third_answer = third_answer.await.unwrap().unwrap();
    assert_eq!(
        (third_answer.state, third_answer.is_recorded),
        (ENDING, true)
    );

    // The power fails before anything was tried for the two.
    node.crash(site).await;
    second_answer.abort();
    assert_eq!(site.sent(), (3, 0));
    let node = selectors.start_node().await;
    for claim in [second, third] {
        let after = site.look_up(&node, claim).await;
        assert_eq!(after.state, ENDING);
        assert_eq!(after.ending.unwrap().cause, EndCause::Released);
    }
    site.device.resume_answering();
    site.pass(2 * MINUTE).await;
    for claim in [first, second, third] {
        assert_eq!(site.look_up(&node, claim).await.state, RELEASED);
    }
    assert_eq!(site.sent(), (3, 3));
}

#[tokio::test(start_paused = true)]
async fn the_ends_of_all_that_wait_are_one_change_of_the_ledger() {
    let mut changes = Vec::new();
    for count in [1, 12] {
        let (selectors, node, claims) = in_force(13).await;
        let site = &selectors.site;
        site.device.stop_answering();
        let first = release(&node, claims[0]);
        site.pass(SECOND / 10).await;
        let before = site.changes();
        let waiting: Vec<_> = claims[1..=count]
            .iter()
            .map(|id| release(&node, *id))
            .collect();
        // Their ends are decided together, and the one whose slot is tried first is answered after that.
        let ends = || {
            let open = node.commands.open_claims().into_iter();
            open.filter(|claim| claim.state == ENDING && claim.is_recorded)
                .count()
        };
        site.pass_until(SECOND / 20, || ends() > 1).await;
        assert_eq!(ends(), 1 + count);
        assert!(waiting[1..].iter().all(JoinHandle::is_finished));
        assert!(first.is_finished());
        changes.push(site.changes() - before);
    }
    assert_eq!(changes[0], changes[1]);
}

/// The power fails as soon as the device is asked, and each was asked for while the end of another was stored.
#[test]
fn releases_that_come_while_the_disk_is_busy_are_stored_before_the_device_is_asked() {
    with_one_thread_for_the_disk(async {
        let (selectors, node, claims) = in_force(3).await;
        let site = &selectors.site;
        node.halt(Halt::BeforeRelease);
        let mut disk = BusyDisk::new();
        let first = release(&node, claims[0]);
        disk.the_claim_that(&node, |claim| claim.release_tries == 1)
            .await;
        let second = release(&node, claims[1]);
        disk.the_claim_that(&node, |claim| {
            claim.id == claims[1] && claim.state == ENDING
        })
        .await;
        let third = release(&node, claims[2]);
        drop(disk);
        site.pass(SECOND).await;
        // Nobody waits for the try of another one.
        assert!(second.is_finished() && third.is_finished());
        node.crash(site).await;
        first.abort();
        let node = selectors.start_node().await;
        site.pass(20 * SECOND).await;
        for claim in claims {
            let over = site.look_up(&node, claim).await;
            assert_eq!(over.state, RELEASED);
        }
        assert_eq!(site.sent(), (3, 3));
    });
}

/// A write reads the ledger, and then the slot of its point when that is in doubt.
#[test]
fn a_release_that_comes_while_a_write_begins_is_stored_before_the_slot_is_read() {
    with_one_thread_for_the_disk(async {
        let (selectors, node, claims) = in_force(2).await;
        let site = &selectors.site;
        site.claim(&node, set("a", 21.0)).await;
        node.device_was_lost();
        let mut disk = BusyDisk::new();
        let write = tokio::spawn(node.commands.write(set("b", 24.0)));
        // No time passes, so only the write can put the claims in doubt. It has begun then, and waits until that is stored.
        disk.the_claim_that(&node, |claim| claim.state == ClaimState::Unconfirmed)
            .await;
        let release = release(&node, claims[1]);
        drop(disk);
        assert_eq!(site.finish(write).await.unwrap().outcome, Outcome::Applied);
        let over = site.finish(release).await.unwrap().unwrap();
        assert_eq!(over.state, RELEASED);
    });
}

#[tokio::test(start_paused = true)]
async fn a_second_release_sends_nothing_by_itself_and_has_the_next_try_made_now() {
    let (selectors, node, claims) = in_force(1).await;
    let site = &selectors.site;
    site.device.stop_answering();
    site.finish(node.release(claims[0])).await.unwrap();
    // The waits between two tries have grown by then.
    site.pass(10 * MINUTE).await;
    let before = tries(&node, id(2)) + 1;
    site.pass_until(SECOND, || tries(&node, id(2)) == before)
        .await;
    site.pass(30 * SECOND).await;
    assert_eq!(tries(&node, id(2)), before);
    let asked: Vec<_> = (0..60).map(|_| release(&node, claims[0])).collect();
    for answer in asked {
        let ending = answer.await.unwrap().unwrap();
        assert_eq!((ending.state, ending.release_tries), (ENDING, before));
    }
    site.pass(30 * SECOND).await;
    assert_eq!(tries(&node, id(2)), before + 1);
    site.device.resume_answering();
    site.pass(SECOND).await;
    // On a device that answers it is over by itself then.
    release(&node, claims[0]).await.unwrap().unwrap();
    site.pass(5 * SECOND).await;
    assert_eq!(site.look_up(&node, claims[0]).await.state, RELEASED);
    assert_eq!(site.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn writes_and_releases_wait_in_lines_of_their_own() {
    let (selectors, node, claims) = in_force(2).await;
    let site = &selectors.site;
    site.device.answer_after(SECOND / 4);
    let write = |number: usize| {
        let request = set(&format!("key-{number}"), 20.0 + (number % 2) as f64);
        tokio::spawn(node.commands.write(request))
    };
    let refused = |answer: &Answer| match &answer.outcome {
        Outcome::Refused(why) => why.rule.code(),
        other => panic!("{other:?}"),
    };
    let running = write(0);
    site.pass(SECOND / 10).await;
    let writes: Vec<_> = (1..=64).map(write).collect();
    yield_now().await;
    assert_eq!(refused(&write(65).await.unwrap()), "too_many_waiting");

    // As many releases wait as well, and no write takes the place of one, or the other way round.
    let releases: Vec<_> = (0..64)
        .map(|number| release(&node, claims[number % 2]))
        .collect();
    yield_now().await;
    let one_more = node.commands.release(end_of(claims[0])).await;
    assert_eq!(one_more, Err(ReleaseRefused::TooManyWaiting));
    site.pass_until(SECOND / 20, || releases.iter().all(JoinHandle::is_finished))
        .await;
    assert!(running.is_finished());
    assert!(!writes[0].is_finished());
    for answer in releases {
        answer.await.unwrap().unwrap();
    }
    site.pass_until(SECOND / 20, || writes[0].is_finished())
        .await;
    for answer in writes {
        let answer = site.finish(answer).await.unwrap();
        assert_eq!(answer.outcome, Outcome::Applied);
    }
    assert_eq!(site.sent(), (2 + 65, 2));
}

#[tokio::test(start_paused = true)]
async fn one_release_is_answered_when_it_is_over_and_of_several_only_the_first() {
    let (selectors, node, claims) = in_force(5).await;
    let site = &selectors.site;
    site.device.answer_after(SECOND / 2);
    // Alone, also while the device is asked for something else.
    let write = tokio::spawn(node.commands.write(set("a", 21.0)));
    site.pass(SECOND / 10).await;
    let alone = site.release(&node, claims[0]).await.unwrap();
    assert!(write.is_finished());
    assert_eq!((alone.state, alone.release_tries), (RELEASED, 1));

    let asked = site.now();
    let several: Vec<_> = claims[1..].iter().map(|id| release(&node, *id)).collect();
    site.pass_until(SECOND / 20, || {
        several[1..].iter().all(JoinHandle::is_finished)
    })
    .await;
    let took = site.now().checked_duration_since(asked).unwrap();
    assert!(took < SECOND / 2, "{took:?}");
    assert!(!several[0].is_finished());
    for (number, answer) in several.into_iter().enumerate() {
        let claim = site.finish(answer).await.unwrap().unwrap();
        let expected = if number == 0 {
            (RELEASED, 1)
        } else {
            (ENDING, 0)
        };
        assert_eq!((claim.state, claim.release_tries), expected);
        assert!(claim.is_recorded);
    }
    site.pass(20 * SECOND).await;
    assert_eq!(site.sent(), (6, 5));
}

#[tokio::test(start_paused = true)]
async fn whoever_asks_for_the_same_release_all_the_time_keeps_no_write_from_its_turn() {
    let (selectors, node, claims) = in_force(1).await;
    let site = &selectors.site;
    site.device.stop_answering();
    drop(node.release(claims[0]));
    site.pass(SECOND / 10).await;
    let write = tokio::spawn(node.commands.write(set("a", 21.0)));
    let asked = site.now();
    let mut answers = Vec::new();
    while !write.is_finished() {
        answers.push(release(&node, claims[0]));
        site.pass(SECOND / 20).await;
        // The try that runs, and its own read of the slot.
        let took = site.now().checked_duration_since(asked).unwrap();
        assert!(took <= 2 * ONE_CALL, "{took:?}");
    }
    let Outcome::Refused(why) = write.await.unwrap().outcome else {
        panic!("it was written");
    };
    assert_eq!(why.rule.code(), "device_unreachable");
}

#[tokio::test(start_paused = true)]
async fn a_release_comes_before_a_write_to_the_same_point_that_waits() {
    let (site, node) = Site::with_node().await;
    let first = site.claim(&node, set("a", 21.0)).await;
    site.device.answer_after(SECOND / 4);
    let running = tokio::spawn(node.commands.write(turn("fan", true)));
    site.pass(SECOND / 10).await;
    let write = tokio::spawn(node.commands.write(set("b", 24.0)));
    yield_now().await;
    let over = site.release(&node, first.id).await.unwrap();
    assert!(running.is_finished());
    assert_eq!(over.state, RELEASED);
    assert!(!write.is_finished());
    let second = site.finish(write).await.unwrap().claim.unwrap();
    assert_eq!(second.state, ClaimState::Applied);
    assert_eq!(second.replaces, None);
    assert_eq!(site.held().await, Some(24.0));
    assert_eq!(site.sent(), (3, 1));
}

/// The write is in the ledger in its place already, and the release comes before it goes out.
#[tokio::test(start_paused = true)]
async fn a_claim_that_is_released_while_a_write_takes_its_place_does_not_come_back() {
    let (site, node) = Site::with_node().await;
    let first = site.claim(&node, set("a", 21.0)).await;
    site.pass(5 * SECOND).await;
    // The slot is read once more before the write, and that takes its time.
    node.device_was_lost();
    site.device.answer_after(SECOND / 2);
    node.halt(Halt::BeforeWrite);
    let write = tokio::spawn(node.commands.write(set("b", 24.0)));
    site.pass(SECOND / 10).await;
    let ending = site.release(&node, first.id).await.unwrap();
    assert_eq!((ending.state, ending.is_recorded), (ENDING, true));
    assert!(!write.is_finished());
    node.crash(&site).await;
    write.abort();
    assert_eq!(site.sent(), (1, 0));

    let node = site.start_node(boot("first", false)).await;
    site.pass(20 * SECOND).await;
    let first = site.look_up(&node, first.id).await;
    assert_eq!(first.state, RELEASED);
    assert_eq!(site.held().await, None);
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.sent(), (1, 1));
}

/// In a boot without a clock it counts as ended before anybody releases it, and the ledger has that only then.
#[tokio::test(start_paused = true)]
async fn the_end_of_the_claim_before_is_in_the_ledger_when_its_release_is_answered() {
    let (site, node) = Site::with_node().await;
    let first = site.claim(&node, set("a", 21.0)).await;
    node.halt(Halt::BeforeWrite);
    let write = tokio::spawn(node.commands.write(set("b", 24.0)));
    site.pass(SECOND).await;
    node.crash(&site).await;
    write.abort();

    let node = site.start_node(boot("second", false)).await;
    for _ in 0..2 {
        let ending = site.release(&node, first.id).await.unwrap();
        assert_eq!((ending.state, ending.is_recorded), (ENDING, true));
        let end = ending.ending.unwrap();
        assert_eq!(end.cause, EndCause::Restarted);
        assert_eq!(site.look_up(&node, first.id).await.ending, Some(end));
    }
    site.pass(20 * SECOND).await;
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (1, 1));
}

/// Both claims of the point are released between the commit of the later one and its write.
#[test]
fn a_claim_that_is_released_right_before_its_write_goes_out_ends_right_after_it() {
    with_one_thread_for_the_disk(async {
        let (site, node) = Site::with_node().await;
        let first = site.claim(&node, set("a", 21.0)).await;
        let mut disk = BusyDisk::new();
        let write = tokio::spawn(node.commands.write(set("b", 24.0)));
        // The path has the write now, and asks the disk for its key.
        yield_now().await;
        let earlier = release(&node, first.id);
        let is_pending = |claim: &Claim| claim.state == ClaimState::Pending;
        let pending = disk.the_claim_that(&node, is_pending).await;
        let over = release(&node, pending.id);
        drop(disk);
        let written = site.finish(write).await.unwrap();
        assert_eq!(written.outcome, Outcome::Applied);
        // Nothing else is due, and it does not wait for that.
        let took = time_until(&site, || over.is_finished()).await;
        assert!(took < SECOND / 2, "{took:?}");
        assert_eq!(over.await.unwrap().unwrap().state, RELEASED);
        assert!(earlier.await.unwrap().unwrap().ending.is_some());
        assert_eq!(site.held().await, None);
        assert_eq!(site.sent(), (2, 1));
    });
}

#[tokio::test(start_paused = true)]
async fn a_release_of_a_claim_on_a_device_that_cannot_be_asked_is_answered_at_once() {
    let (mut site, node) = Site::with_node().await;
    let claim = site
        .claim(&node, lasting(60 * MINUTE, turn("a", true)))
        .await;
    site.exchange(crate::wire::INSTANCE + 1).await;
    site.pass(MINUTE).await;
    let asked = site.now();
    let ending = site.release(&node, claim.id).await.unwrap();
    assert_eq!((ending.state, ending.is_recorded), (ENDING, true));
    let took = site.now().checked_duration_since(asked).unwrap();
    assert!(took < SECOND, "{took:?}");
    assert_eq!(site.slots(FAN).await, []);
    assert_eq!(site.sent(), (1, 0));
}
