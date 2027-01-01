//! What a part of the node may still command once it has ended or was given up: nothing but a release.
//!
//! [`any_order`](crate::any_order) has the same part end at any moment, and [looks at each answer](Part::check).

use kelva_base::clock::MonotonicTime;
use kelva_base::id::ClaimId;
use kelva_base::supervision::Fence;
use kelva_points::command::{
    Answer, AskedEnd, Claim, ClaimState, Commands, EndCause, LossRefused, Outcome, Refusal,
    ReleaseRefused, Sent, WriteRequest,
};
use rusqlite::Connection;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::slow_disk::{NEVER_READ, READ_AGAIN, Slots, Unwaited, request, start};
use crate::support::{
    Folder, Halt, MINUTE, Node, Releaser, SECOND, Site, boot, end_of, lasting, set, turn,
};

const RELEASED: ClaimState = ClaimState::Over(EndCause::Released);

/// A part of the node that commands, such as the API, and is started again whenever it has ended.
pub struct Part {
    fence: Fence,
    pub commands: Commands,
    /// Which start this is.
    pub number: usize,
    /// When each start ended.
    ended: Vec<MonotonicTime>,
}

impl Part {
    pub fn start(node: &Node) -> Self {
        let fence = Fence::default();
        Self {
            commands: node.commands.for_part(fence.pass()).unwrap(),
            fence,
            number: 0,
            ended: Vec::new(),
        }
    }

    /// Ends this start.
    pub fn end(&mut self, now: MonotonicTime) {
        self.fence.close();
        // It ends once.
        if !self.is_over() {
            self.ended.push(now);
        }
    }

    pub const fn is_over(&self) -> bool {
        self.ended.len() > self.number
    }

    /// Begins another start, which needs the disk.
    pub fn start_again(&mut self, node: &Node) {
        *self = Self {
            number: self.ended.len(),
            ended: std::mem::take(&mut self.ended),
            ..Self::start(node)
        };
    }

    /// Whatever was asked through the handle of start `number` began before the end of that start, or was refused for it.
    pub fn check(&self, number: usize, answer: &Answer) {
        let Some(ended) = self.ended.get(number) else {
            assert!(!is_refused(&answer.outcome), "{answer:?}");
            return;
        };
        let Some(claim) = &answer.claim else {
            return;
        };
        let began = claim.made.on_boot_clock;
        if is_refused(&answer.outcome) {
            assert!(began >= *ended, "{ended:?} {answer:?}");
            assert_eq!((claim.key.as_ref(), answer.sent), (None, Sent::No));
        } else {
            assert!(began <= *ended, "{ended:?} {answer:?}");
        }
    }

    async fn write(&self, site: &Site, request: WriteRequest) -> Answer {
        site.finish(self.commands.write(request)).await
    }

    /// Asks for a release in a way that the test device knows of.
    fn releaser(&self, node: &Node) -> Releaser {
        node.releaser.through(self.commands.clone())
    }

    async fn release(
        &self,
        site: &Site,
        node: &Node,
        claim: ClaimId,
    ) -> Result<Claim, ReleaseRefused> {
        site.finish(self.releaser(node).release(claim)).await
    }
}

/// Whether the part that asked was over.
fn is_refused(outcome: &Outcome) -> bool {
    matches!(outcome, Outcome::Refused(why) if why.rule == Refusal::PartEnded)
}

/// It wrote nothing, and is in the ledger without its key, from a time at which nobody trusted the clock.
#[track_caller]
fn assert_refused(site: &Site, answer: &Answer) {
    assert_refused_when(site, answer, false);
}

/// The same, with whether the clock was trusted.
#[track_caller]
fn assert_refused_when(site: &Site, answer: &Answer, clock_was_trusted: bool) {
    assert!(is_refused(&answer.outcome), "{answer:?}");
    assert_eq!(answer.sent, Sent::No);
    let claim = answer.claim.as_ref().unwrap();
    let row = "SELECT outcome_code || ' ' || write_sent || ' ' || coalesce(request_key, 'no key'), clock_trusted
        FROM points_claim WHERE claim = ?1";
    let row: (String, bool) = site.wire.in_ledger(|ledger| {
        let row = ledger.query_row(row, [claim.id.to_string()], |row| row.try_into());
        row.unwrap()
    });
    assert_eq!(row, ("part_ended no no key".to_owned(), clock_was_trusted));
}

/// Something that a task of a part does once it comes free: it hangs until then.
fn hangs<T: Send + 'static>(
    then: impl Future<Output = T> + Send + 'static,
) -> (oneshot::Sender<()>, JoinHandle<T>) {
    let (let_go, waits) = oneshot::channel();
    let task = tokio::spawn(async move {
        waits.await.unwrap();
        then.await
    });
    (let_go, task)
}

/// Such as a request that hung for twenty minutes: the abort of its task does not reach it.
#[tokio::test(start_paused = true)]
async fn what_comes_free_after_its_part_was_given_up_writes_nothing_and_releases_all_the_same() {
    let (site, node) = Site::with_node().await;
    let part = Part::start(&node);
    let held = part.write(&site, turn("a", true)).await.claim.unwrap();
    let commands = part.commands.clone();
    let (write_goes, write) = hangs(async move { commands.write(set("b", 22.0)).await });
    let releaser = part.releaser(&node);
    let (release_goes, release) = hangs(async move { releaser.release(held.id).await });
    part.fence.close();
    site.pass_quickly(20 * MINUTE).await;
    // What it has left stays in force until somebody releases it, or its time comes.
    let [open] = &node.commands.open_claims()[..] else {
        panic!("{:?}", site.rows());
    };
    assert_eq!((open.id, open.state), (held.id, ClaimState::Applied));

    write_goes.send(()).unwrap();
    assert_refused(&site, &site.finish(write).await.unwrap());
    assert_eq!(site.sent(), (1, 0));
    release_goes.send(()).unwrap();
    let released = site.finish(release).await.unwrap().unwrap();
    assert_eq!(released.state, RELEASED);
    assert_eq!(site.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn a_write_under_way_runs_to_its_end_and_one_that_waits_is_carried_out_for_the_next_start() {
    let (site, node) = Site::with_node().await;
    let mut part = Part::start(&node);
    site.device.answer_after(4 * SECOND / 10);
    let under_way = tokio::spawn(part.commands.write(set("a", 20.0)));
    let waits = tokio::spawn(part.commands.write(turn("b", true)));
    let is_pending = || !node.commands.open_claims().is_empty();
    site.pass_until(SECOND / 20, is_pending).await;
    assert_eq!(site.sent(), (0, 0));
    part.end(site.now());
    part.start_again(&node);
    let answer = site.finish(under_way).await.unwrap();
    assert_eq!(answer.outcome, Outcome::Applied);
    assert_refused(&site, &site.finish(waits).await.unwrap());
    assert_eq!(site.sent(), (1, 0));

    let answer = part.write(&site, turn("b", true)).await;
    assert_eq!(answer.outcome, Outcome::Applied);
    assert_eq!(site.sent(), (2, 0));
    // The next start goes on with what the one before has left.
    let [first, second] = [0, 1].map(|number| node.commands.open_claims()[number].id);
    let longer = part.write(&site, set("c", 20.0)).await.claim.unwrap();
    assert_eq!(longer.replaces, Some(first));
    // Nobody can tell its value from the one before until it cannot land any more.
    site.pass(10 * SECOND).await;
    for claim in [longer.id, second] {
        let released = part.release(&site, &node, claim).await.unwrap();
        assert_eq!(released.state, RELEASED);
    }
    assert_eq!(node.commands.open_claims(), []);
}

/// The slot has to be read first, because the driver had lost the device. The claim is not made before that.
#[tokio::test(start_paused = true)]
async fn a_write_that_has_begun_is_not_refused_before_its_claim_is_made() {
    let (site, node) = Site::with_node().await;
    let part = Part::start(&node);
    let earlier = part.write(&site, set("a", 20.0)).await.claim.unwrap();
    site.device.answer_after(4 * SECOND / 10);
    node.device_was_lost();
    let answer = tokio::spawn(part.commands.write(set("b", 22.0)));
    let is_in_doubt = || node.commands.open_claims()[0].state == ClaimState::Unconfirmed;
    site.pass_until(SECOND / 20, is_in_doubt).await;
    part.fence.close();
    let open: Vec<_> = node.commands.open_claims();
    assert_eq!((open.len(), open[0].id), (1, earlier.id));
    let answer = site.finish(answer).await.unwrap();
    assert_eq!(answer.outcome, Outcome::Applied);
    assert_eq!(answer.claim.unwrap().replaces, Some(earlier.id));
}

/// The ledger rests because the store was busy, so the ends that are due go before the write that was taken from the
/// line. Its part ends meanwhile.
#[tokio::test(start_paused = true)]
async fn a_write_that_was_taken_from_the_line_and_has_not_begun_is_refused() {
    let (site, node) = Site::with_node().await;
    let part = Part::start(&node);
    for request in [set("a", 20.0), turn("b", true)] {
        part.write(&site, lasting(MINUTE, request)).await;
    }
    site.device.answer_after(SECOND / 10);
    let other = Connection::open(site.folder.file()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    site.wire.storage_fails(true);
    site.pass_until(SECOND / 20, || site.sent().1 == 1).await;
    // The path is at the first of the two ends.
    let answer = tokio::spawn(part.commands.write(set("c", 22.0)));
    site.pass_until(SECOND / 20, || site.sent().1 == 2).await;
    assert!(!answer.is_finished());
    part.fence.close();
    other.execute_batch("ROLLBACK").unwrap();
    let answer = site.finish(answer).await.unwrap();
    site.wire.storage_fails(false);
    site.pass(3 * SECOND).await;
    assert_refused(&site, &answer);
    assert_eq!(site.sent(), (2, 2));
}

/// One of them waits in the line of the start that ends, or hangs before it, and the other one comes through the next
/// start.
#[tokio::test(start_paused = true)]
async fn of_two_requests_with_one_key_the_one_of_the_next_start_is_in_force_and_never_both() {
    for hangs_first in [false, true] {
        let (site, node) = Site::with_node().await;
        let mut part = Part::start(&node);
        site.device.answer_after(4 * SECOND / 10);
        let _under_way = tokio::spawn(part.commands.write(turn("a", true)));
        site.pass(SECOND / 10).await;
        let commands = part.commands.clone();
        let (goes, old) = hangs(async move { commands.write(set("b", 22.0)).await });
        let mut goes = Some(goes);
        if !hangs_first {
            goes.take().unwrap().send(()).unwrap();
            site.pass(SECOND / 10).await;
        }
        part.end(site.now());
        part.start_again(&node);
        let new = part.commands.write(set("b", 22.0));
        let in_force = if let Some(goes) = goes {
            // It finds the other one in force, with its key.
            let new = site.finish(new).await;
            goes.send(()).unwrap();
            assert_refused(&site, &site.finish(old).await.unwrap());
            new
        } else {
            let new = tokio::spawn(new);
            assert_refused(&site, &site.finish(old).await.unwrap());
            site.finish(new).await.unwrap()
        };
        assert_eq!(in_force.outcome, Outcome::Applied);
        assert_eq!(site.sent(), (2, 0));
        // The key is still the one of the claim that is in force.
        let again = part.write(&site, set("b", 22.0)).await.claim.unwrap();
        assert_eq!(again.id, in_force.claim.unwrap().id);
        assert_eq!(site.sent(), (2, 0));
    }
}

/// Whoever goes on with a write asks for another one, which takes the place of the first. So a release that comes late
/// names a claim that is over.
#[tokio::test(start_paused = true)]
async fn a_late_release_of_a_part_that_is_over_ends_its_claim_and_not_the_one_that_somebody_placed_since()
 {
    for is_extended in [false, true] {
        let (site, node) = Site::with_node().await;
        let mut part = Part::start(&node);
        let first = part.write(&site, set("a", 22.0)).await.claim.unwrap();
        let releaser = part.releaser(&node);
        let (goes, late) = hangs(async move { releaser.release(first.id).await });
        part.end(site.now());
        part.start_again(&node);
        let mut longer = None;
        if is_extended {
            let request = lasting(300 * MINUTE, set("b", 22.0));
            longer = part.write(&site, request).await.claim;
        }
        goes.send(()).unwrap();
        let late = site.finish(late).await.unwrap();
        let open = node.commands.open_claims();
        if let Some(longer) = longer {
            assert_eq!(late, Err(ReleaseRefused::NotOpen(first.id)));
            assert_eq!(open, [longer]);
            assert_eq!(site.held().await, Some(22.0));
        } else {
            assert_eq!(late.unwrap().state, RELEASED);
            assert_eq!(open, []);
            assert_eq!(site.held().await, None);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_end_of_a_part_takes_nothing_from_the_node_itself_or_from_another_part() {
    let (site, node) = Site::with_node().await;
    let (ends, goes_on) = (Part::start(&node), Part::start(&node));
    ends.fence.close();
    let claim = goes_on.write(&site, set("a", 22.0)).await.claim.unwrap();
    assert_eq!(claim.outcome, Outcome::Applied);
    let of_the_node = site.write(&node, turn("b", true)).await;
    assert_eq!(of_the_node.outcome, Outcome::Applied);

    // No time is taken off for a part that is over.
    let before = site.left(&claim, "first");
    let lost = ends.commands.clone();
    let lost = site.finish(async move { lost.time_was_lost(MINUTE).await });
    assert_eq!(lost.await, Err(LossRefused::PartEnded));
    let left = || site.left(&node.commands.open_claims()[0], "first");
    assert!(before - left() < SECOND);
    let lost = node.commands.clone();
    let lost = site.finish(async move { lost.time_was_lost(MINUTE).await });
    assert_eq!(lost.await, Ok(()));
    assert!(before - left() >= MINUTE);

    // To read is no command. What a write would be is said by the write alone.
    let commands = ends.commands.clone();
    let found = site.finish(async move { commands.claim(claim.id).await });
    assert_eq!(found.await.unwrap().unwrap().id, claim.id);
    let repeat = ends.commands.repeat_of_open(&set("a", 22.0)).unwrap();
    assert_eq!(repeat.claim.unwrap().id, claim.id);
    assert_refused(&site, &ends.write(&site, set("a", 22.0)).await);
}

/// The refusal needs neither the disk nor the device. After a loss of power the key is free as well.
#[tokio::test(start_paused = true)]
async fn a_part_that_is_over_is_refused_while_the_disk_or_the_device_is_gone_and_keeps_no_key() {
    let (site, node) = Site::with_node().await;
    let part = Part::start(&node);
    part.fence.close();
    site.take_file_away();
    let answer = part.write(&site, set("a", 22.0)).await;
    assert!(is_refused(&answer.outcome), "{answer:?}");
    assert!(!answer.claim.as_ref().unwrap().is_recorded);
    site.bring_file_back(Some(&node)).await;
    assert_refused(&site, &answer);
    site.device.stop_answering();
    site.pass(MINUTE).await;
    assert_refused(&site, &part.write(&site, set("a", 22.0)).await);
    assert_eq!(site.sent(), (0, 0));

    node.halt(Halt::BeforeWrite);
    drop(part);
    node.crash(&site).await;
    site.device.resume_answering();
    let node = site.start_node(boot("second", true)).await;
    let part = Part::start(&node);
    let answer = part.write(&site, set("a", 22.0)).await;
    assert_eq!(answer.outcome, Outcome::Applied);
    assert_eq!(site.sent(), (1, 0));
    part.fence.close();
    assert_refused_when(&site, &part.write(&site, set("b", 22.0)).await, true);
}

/// A read that hung has a thread and a connection of its own, and the others of its start wait behind it.
#[test]
fn a_read_that_never_ends_holds_up_no_other_handle() {
    let runtime = Unwaited::new();
    runtime.block_on(async {
        let (folder, slots) = (Folder::new(), Slots::default());
        let node = start(&folder, &slots);
        let of = |fence: &Fence| node.for_part(fence.pass()).unwrap();
        let (one, other) = (Fence::default(), Fence::default());
        let (hanging, before) = (of(&one), of(&other));
        let claim = node.write(request(1, AskedEnd::Default)).await.claim;
        let claim = claim.unwrap().id;
        node.release(end_of(claim)).await.unwrap();
        let file = Connection::open(folder.file()).unwrap();
        file.execute_batch(NEVER_READ).unwrap();
        let hung = tokio::spawn(async move { hanging.claim(claim).await });
        assert!(timeout(SECOND / 2, hung).await.is_err());
        file.execute_batch(READ_AGAIN).unwrap();
        for commands in [&node, &before, &of(&other)] {
            let found = timeout(5 * SECOND, commands.claim(claim)).await;
            assert_eq!(found.unwrap().unwrap().unwrap().state, RELEASED);
        }
    });
}
