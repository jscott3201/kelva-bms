//! What the log says at INFO while the command path works: every change on the equipment, and nothing else.

use std::io;
use std::sync::{Arc, Mutex};

use bacnet_types::primitives::PropertyValue;
use kelva_base::id::ClaimId;
use kelva_points::command::{Claim, ClaimState, EndCause, Outcome, WriteRequest};
use kelva_points::sample::Value;
use kelva_points::text::FieldText;
use tracing::Dispatch;
use tracing::subscriber::{DefaultGuard, NoSubscriber, set_default};
use tracing_subscriber::fmt;

use crate::support::{
    Halt, MINUTE, Node, SECOND, SETPOINT, Site, boot, end_of, end_the_wait, id, in_run, lasting,
    set, turn, waiting,
};
use crate::wire::{Fate, LONGEST_WAIT};

/// What this thread logs, for as long as it is there. The command path runs on the thread of its test.
pub struct Log {
    lines: Arc<Mutex<Vec<u8>>>,
    _until: DefaultGuard,
    /// A log that takes nothing. With only one log in the process, a line that another thread is the first to write,
    /// without a log of its own, counts as unwanted by every thread from then on. With two of them each is asked.
    _second: Dispatch,
}

struct Lines(Arc<Mutex<Vec<u8>>>);

impl io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    pub fn new() -> Self {
        let lines = Arc::<Mutex<Vec<u8>>>::default();
        let writer = Arc::clone(&lines);
        let log = fmt()
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(move || Lines(Arc::clone(&writer)));
        Self {
            lines,
            _until: set_default(log.finish()),
            _second: Dispatch::new(NoSubscriber::new()),
        }
    }

    /// Every line that begins with `words` after its level, and has `claim`.
    pub fn of(&self, claim: &str, words: &str) -> Vec<String> {
        let begins = format!("{words} claim={claim} ");
        let mut lines = self.all();
        lines.retain(|line| line.split_once(' ').unwrap().1.trim().starts_with(&begins));
        lines
    }

    fn all(&self) -> Vec<String> {
        let text = String::from_utf8(self.lines.lock().unwrap().clone()).unwrap();
        text.lines().map(|line| line.trim().to_owned()).collect()
    }

    /// The lines since the last call.
    fn take(&self) -> Vec<String> {
        let lines = self.all();
        self.lines.lock().unwrap().clear();
        lines
    }
}

const NOTHING: [&str; 0] = [];

/// A line that is about `claim`, which is on the point with the number `on`.
fn line(level: &str, words: &str, claim: ClaimId, on: u8, rest: &str) -> String {
    let ids = format!("claim={claim} point={} level=\"operator\"", id(on));
    format!("{level} {words} {ids}{rest}")
}

/// What a write says of `claim` that lands at once.
fn lands(claim: ClaimId, on: u8) -> [String; 2] {
    let reason = " reason_length=20 reason=\"the room is too cold\"";
    [
        line("INFO", "a write is accepted", claim, on, reason),
        line("INFO", "a write is sent", claim, on, " outcome=\"applied\""),
    ]
}

/// What is said of `claim`, which landed, when `cause` ends it.
fn ends(claim: ClaimId, on: u8, cause: EndCause) -> [String; 2] {
    let cause = format!(" cause=\"{}\"", cause.code());
    let applied = format!("{cause} outcome=\"applied\"");
    [
        line("INFO", "a write is to end", claim, on, &cause),
        line("INFO", "a write has ended", claim, on, &applied),
    ]
}

/// The one line of a write that was refused, and the claim of it.
async fn refused(site: &Site, node: &Node, log: &Log, request: WriteRequest) -> Claim {
    let on = if request.point == id(2) { 2 } else { 1 };
    let answer = site.write(node, request).await;
    let Outcome::Refused(why) = &answer.outcome else {
        panic!("{answer:?}");
    };
    let rule = format!(" rule=\"{}\"", why.rule.code());
    let claim = answer.claim.unwrap();
    let line = line("INFO", "a write is refused", claim.id, on, &rule);
    assert_eq!(log.take(), [line]);
    claim
}

#[tokio::test(start_paused = true)]
async fn a_write_and_its_release_have_a_line_for_each_step_and_a_repeat_has_none() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    assert_eq!(log.take(), NOTHING);
    let claim = site.claim(&node, turn("a", true)).await.id;
    assert_eq!(log.take(), lands(claim, 2));
    // The same request again is no write, and a slot that is read back as it was is no news.
    assert_eq!(site.claim(&node, turn("a", true)).await.id, claim);
    site.pass(10 * MINUTE).await;
    assert_eq!(log.take(), NOTHING);

    let mut request = end_of(claim);
    request.reason = Some(FieldText::new("it is warm\nINFO a write has ended"));
    let over = site.finish(node.commands.release(request)).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    let [to_end, ended] = ends(claim, 2, EndCause::Released);
    // The line break of the reason begins no line of the log.
    let reason = " reason_length=33 reason=\"it is warm\u{fffd}INFO a write has ended\"";
    assert_eq!(log.take(), [to_end + reason, ended]);
    assert!(site.release(&node, claim).await.is_err());
    site.pass(10 * MINUTE).await;
    assert_eq!(log.take(), NOTHING);
}

#[tokio::test(start_paused = true)]
async fn a_write_whose_time_is_over_says_so_when_it_is_to_end_and_when_it_has() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    let request = lasting(MINUTE, set("a", 21.0));
    let claim = site.claim(&node, request).await.id;
    assert_eq!(log.take(), lands(claim, 1));
    site.pass(MINUTE + 3 * SECOND).await;
    assert_eq!(site.held().await, None);
    assert_eq!(log.take(), ends(claim, 1, EndCause::Expired));
}

/// Neither who asked nor the key, the value or the reason of a write that is refused.
#[tokio::test(start_paused = true)]
async fn a_write_that_is_refused_has_one_line_with_its_rule_and_nothing_that_the_caller_wrote() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    let mut request = set("a", 99.0);
    refused(&site, &node, &log, request.clone()).await;
    // A reason with a line break is one.
    request.value = Value::Number(21.0);
    request.reason = FieldText::new("cold\nINFO a write is accepted");
    refused(&site, &node, &log, request.clone()).await;
    request.point = id(2);
    refused(&site, &node, &log, request).await;
}

/// A write of which the ledger has nothing has no claim that could tell of it.
#[tokio::test(start_paused = true)]
async fn a_write_that_is_refused_without_a_claim_has_its_line_too() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    site.device.answer_after(SECOND / 4);
    let first = tokio::spawn(node.commands.write(set("first", 20.0)));
    site.pass(SECOND / 4).await;
    let waiting: Vec<_> = (0..64)
        .map(|number| tokio::spawn(node.commands.write(turn(&format!("key-{number}"), true))))
        .collect();
    tokio::task::yield_now().await;
    log.take();
    let answer = site.write(&node, set("last", 22.0)).await;
    assert_eq!(answer.claim, None);
    let words = "INFO a write is refused";
    let ids = format!("point={} level=\"operator\"", id(1));
    let line = |rule: &str| format!("{words} {ids} rule=\"{rule}\"");
    let mut refusals = log.take();
    refusals.retain(|line| line.starts_with(words));
    assert_eq!(refusals, [line("too_many_waiting")]);
    site.device.answer_truly();
    site.finish(first).await.unwrap();
    for answer in waiting {
        site.finish(answer).await.unwrap();
    }

    // The disk takes nothing, and so many refusals wait for it that the next one is not kept.
    site.take_file_away();
    for number in 0..64 {
        let answer = site
            .write(&node, set(&format!("wrong-{number}"), 99.0))
            .await;
        assert!(answer.claim.is_some());
    }
    log.take();
    let answer = site.write(&node, set("one-more", 99.0)).await;
    assert_eq!(answer.claim, None);
    assert_eq!(log.take(), [line("out_of_range")]);
    site.bring_file_back(Some(&node)).await;
    assert_eq!(log.take(), NOTHING);
}

/// Nobody knows then whether the ledger has a claim for the request already, so none is made for it.
#[tokio::test(start_paused = true)]
async fn a_write_that_is_refused_because_the_ledger_cannot_be_read_has_its_line_too() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    site.edit_ledger("ALTER TABLE points_claim RENAME COLUMN request_key TO other_key");
    let answer = site.write(&node, set("a", 21.0)).await;
    assert!(matches!(answer.outcome, Outcome::Refused(_)), "{answer:?}");
    assert_eq!(answer.claim, None);
    let ids = format!("point={} level=\"operator\"", id(1));
    let line = format!("INFO a write is refused {ids} rule=\"storage_failed\"");
    assert_eq!(log.take(), [line]);
}

/// The line of a release is about the equipment. That the disk does not take it is said elsewhere.
#[tokio::test(start_paused = true)]
async fn while_the_disk_takes_nothing_a_write_is_refused_and_every_end_has_its_line_once() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    let claims = [
        site.claim(&node, lasting(MINUTE, set("a", 21.0))).await.id,
        site.claim(&node, turn("b", true)).await.id,
    ];
    log.take();
    site.take_file_away();
    refused(&site, &node, &log, turn("c", false)).await;
    let over = site.release(&node, claims[1]).await.unwrap();
    assert!(!over.is_recorded);
    assert_eq!(log.take(), ends(claims[1], 2, EndCause::Released));
    site.pass(MINUTE).await;
    assert_eq!(log.take(), ends(claims[0], 1, EndCause::Expired));
    // When the disk has them there is nothing new to say.
    site.bring_file_back(Some(&node)).await;
    site.pass(MINUTE).await;
    assert_eq!(log.take(), NOTHING);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_comes_back_as_it_was_is_no_change_of_a_write_and_a_lost_value_is() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await.id;
    log.take();
    for _ in 0..3 {
        site.device.stop_answering();
        site.pass(MINUTE).await;
        let now = site.look_up(&node, claim).await;
        assert_eq!(now.state, ClaimState::Unconfirmed);
        site.device.resume_answering();
        site.pass(2 * MINUTE).await;
    }
    assert_eq!(log.take(), NOTHING);

    // It restarts and has forgotten the value.
    site.device.stop_answering();
    site.pass(MINUTE).await;
    site.foreign_write(SETPOINT, 8, PropertyValue::Null).await;
    site.device.resume_answering();
    site.pass(2 * MINUTE).await;
    let rest = " cause=\"lost\" outcome=\"applied\"";
    let lost = line("WARN", "a write has ended", claim, 1, rest);
    assert_eq!(log.take(), [lost]);
}

#[tokio::test(start_paused = true)]
async fn a_start_says_nothing_of_a_write_that_goes_on_and_that_of_another_boot_is_to_end() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await.id;
    log.take();
    node.crash(&site).await;
    let node = site.start_node(boot("first", false)).await;
    site.pass(MINUTE).await;
    assert_eq!(site.look_up(&node, claim).await.state, ClaimState::Applied);
    assert_eq!(log.take(), NOTHING);

    // The machine has started anew, and no clock can tell how much of its time is left.
    node.crash(&site).await;
    let _node = site.start_node(boot("second", false)).await;
    site.pass(MINUTE).await;
    assert_eq!(site.held().await, None);
    assert_eq!(log.take(), ends(claim, 1, EndCause::Restarted));
}

#[tokio::test(start_paused = true)]
async fn a_write_in_the_place_of_another_ends_it_and_when_it_never_lands_that_one_goes_on() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    let first = site.claim(&node, set("a", 20.0)).await.id;
    let second = site.claim(&node, set("b", 21.0)).await.id;
    let replaced = |claim| {
        let rest = " cause=\"replaced\" outcome=\"applied\"";
        line("INFO", "a write has ended", claim, 1, rest)
    };
    let ([accepted, sent], [first_accepted, first_sent]) = (lands(second, 1), lands(first, 1));
    let expected = [first_accepted, first_sent, replaced(first), accepted, sent];
    assert_eq!(log.take(), expected);

    site.wire.writes_are(Fate::Lost);
    let third = site.claim(&node, set("c", 22.0)).await.id;
    site.pass(MINUTE).await;
    let [accepted, _] = lands(third, 1);
    let cause = " cause=\"write_failed\"";
    let not_confirmed = " cause=\"write_not_confirmed\"";
    let lines = log.take();
    assert_eq!(
        lines[..3],
        [
            replaced(second),
            accepted,
            line("WARN", "a write is unconfirmed", third, 1, ""),
        ]
    );
    let failed = |cause| line("WARN", "a write has failed", third, 1, cause);
    assert!(
        [failed(cause), failed(not_confirmed)].contains(&lines[3]),
        "{lines:?}"
    );
    let again = " state=\"applied\"";
    let again = line("INFO", "a write is in force again", second, 1, again);
    assert_eq!(lines[4..], [again]);
}

/// The one that a crash leaves without an answer is told of when its slot tells.
#[tokio::test(start_paused = true)]
async fn after_a_crash_in_the_middle_of_a_write_the_log_says_what_came_of_it() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    node.halt(Halt::AfterWrite);
    let _never = tokio::spawn(node.commands.write(set("a", 21.0)));
    site.pass(5 * SECOND).await;
    let claim = node.commands.open_claims()[0].id;
    let [accepted, _] = lands(claim, 1);
    assert_eq!(log.take(), [accepted]);
    node.crash(&site).await;
    let _node = site.start_node(boot("first", false)).await;
    site.pass(MINUTE).await;
    let landed = " outcome=\"applied\"";
    let landed = line("INFO", "a write has landed", claim, 1, landed);
    assert_eq!(log.take(), [landed]);
}

/// The node ends while a write takes the place of another, and nothing of it was sent. The next start has both from
/// the ledger, and says that the first one goes on.
#[tokio::test(start_paused = true)]
async fn after_a_crash_before_a_write_was_sent_the_one_that_it_replaced_is_in_force_again() {
    let log = Log::new();
    let (site, node) = Site::with_node().await;
    let first = site.claim(&node, set("a", 20.0)).await.id;
    node.halt(Halt::BeforeWrite);
    let _never = tokio::spawn(node.commands.write(set("b", 21.0)));
    site.pass(5 * SECOND).await;
    let second = node.commands.open_claims()[0].id;
    assert_ne!(first, second);
    node.crash(&site).await;
    log.take();
    let _node = site.start_node(boot("first", false)).await;
    site.pass(MINUTE).await;
    let failed = " cause=\"write_not_confirmed\"";
    let failed = line("WARN", "a write has failed", second, 1, failed);
    let again = " state=\"applied\"";
    let again = line("INFO", "a write is in force again", first, 1, again);
    assert_eq!(log.take(), [failed, again]);
}

/// The device is away when the node ends, so the ledger does not have which slot decided last. The next start asks the
/// device, and the log says what it finds, once.
#[tokio::test(start_paused = true)]
async fn after_a_start_with_a_lost_device_the_log_says_once_which_slot_decides() {
    let log = Log::new();
    for is_emptied in [true, false] {
        let (site, node) = Site::with_node().await;
        let claim = site.claim(&node, set("a", 21.0)).await.id;
        let another = PropertyValue::Real(18.0);
        site.foreign_write(SETPOINT, 5, another).await;
        site.pass(2 * MINUTE).await;
        let shadowed = line("INFO", "a write is shadowed", claim, 1, " shadowed_by=5");
        let [accepted, sent] = lands(claim, 1);
        assert_eq!(log.take(), [accepted, sent, shadowed.clone()]);
        site.device.stop_answering();
        site.pass(MINUTE).await;
        let now = site.look_up(&node, claim).await;
        assert_eq!(now.state, ClaimState::Unconfirmed);
        node.crash(&site).await;

        if is_emptied {
            site.foreign_write(SETPOINT, 5, PropertyValue::Null).await;
        }
        site.device.resume_answering();
        let _node = site.start_node(boot("first", false)).await;
        site.pass(10 * MINUTE).await;
        let in_control = line("INFO", "a write is in control", claim, 1, "");
        let expected = if is_emptied { in_control } else { shadowed };
        assert_eq!(log.take(), [expected]);
    }
}

/// One line is about the wait, and none about each second of it. What is decided then has the lines of any other end.
#[tokio::test(start_paused = true)]
async fn a_start_that_waits_for_its_clock_says_so_once_and_with_how_many_claims() {
    let log = Log::new();
    let site = Site::new().await;
    let node = site.start_node(boot("first", true)).await;
    let short = lasting(MINUTE, set("a", 21.0));
    let short = site.claim(&node, short).await.id;
    site.claim(&node, turn("b", true)).await;
    node.crash(&site).await;
    log.take();
    let (second, trust) = waiting("second");
    let node = site.start_node(second).await;
    let waits =
        "INFO claims from before the machine started wait until its clock is known claims=2";
    assert_eq!(log.take(), [waits]);
    site.pass_quickly(2 * MINUTE).await;
    assert_eq!(log.take(), NOTHING);
    end_the_wait(&trust, true);
    site.pass(2 * SECOND).await;
    assert_eq!(log.take(), ends(short, 1, EndCause::Expired));
    // The one that is left belongs to this run, so another start in it waits for nothing.
    node.crash(&site).await;
    site.start_node(waiting("second").0).await;
    assert_eq!(log.take(), NOTHING);
}

/// The clock hangs, and nobody says that the wait is over.
#[tokio::test(start_paused = true)]
async fn a_node_that_stops_waiting_for_its_clock_warns_once_and_then_tells_what_it_releases() {
    let log = Log::new();
    let site = Site::new().await;
    let node = site.start_node(boot("first", true)).await;
    let claim = site.claim(&node, set("a", 21.0)).await.id;
    node.crash(&site).await;
    let _node = site.start_node(waiting("second").0).await;
    // The start takes two seconds.
    site.pass_quickly(LONGEST_WAIT - 3 * SECOND).await;
    log.take();
    site.pass(2 * SECOND).await;
    let warns = "WARN claims from before the machine started wait no longer, because the wait for the clock does not end \
                 waited_s=600";
    let mut expected = vec![warns.to_owned()];
    expected.extend(ends(claim, 1, EndCause::Restarted));
    assert_eq!(log.take(), expected);
    site.pass_quickly(2 * LONGEST_WAIT).await;
    assert_eq!(log.take(), NOTHING);
}

/// The setpoint has a claim that waits for nothing, and only the one behind it does. That later claim belongs to this run, or
/// somebody has released it before the machine lost its power. Nobody knows of either whether it has landed.
#[tokio::test(start_paused = true)]
async fn the_line_about_the_wait_counts_no_point_whose_own_claim_does_not_wait() {
    for is_of_this_run in [true, false] {
        let log = Log::new();
        let site = Site::new().await;
        let mut node = site.start_node(boot("first", true)).await;
        site.claim(&node, set("a", 21.0)).await;
        site.claim(&node, turn("b", true)).await;
        let (second, trust) = waiting("second");
        if is_of_this_run {
            node.crash(&site).await;
            node = site.start_node(second).await;
        }
        site.wire.fates_are(Fate::Lost, Fate::Lost);
        let later = site.claim(&node, set("c", 23.0)).await;
        assert_eq!(later.state, ClaimState::Unconfirmed);
        if !is_of_this_run {
            tokio::spawn(node.release(later.id));
            site.pass(SECOND / 5).await;
        }
        node.crash(&site).await;
        let own = site.wire.in_ledger(|ledger| {
            let own = "SELECT made_in_boot || ' ' || state FROM points_claim ORDER BY sequence DESC LIMIT 1";
            ledger.query_row(own, [], |row| row.get::<_, String>(0)).unwrap()
        });
        let expected = if is_of_this_run {
            "second unconfirmed"
        } else {
            "first ending"
        };
        assert_eq!(own, expected);
        log.take();
        site.start_node(in_run("second", &trust)).await;
        let waits = "claims from before the machine started wait until its clock is known";
        let lines = log.take().into_iter().filter(|line| line.contains(waits));
        let lines: Vec<_> = lines.collect();
        assert_eq!(
            lines,
            [format!("INFO {waits} claims=1")],
            "{is_of_this_run}"
        );
    }
}
