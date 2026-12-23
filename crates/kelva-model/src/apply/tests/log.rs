//! What the log says of a gap and of a revision that was taken.

use std::io::{self, Write};

use tracing::Dispatch;
use tracing::subscriber::{DefaultGuard, NoSubscriber, set_default};

use super::*;

/// What this thread logs until the guards are dropped. Everything that a step says is said on the thread that calls it, so
/// what is done with a line is done in the middle of that step.
#[derive(Clone)]
pub(super) struct Log(Arc<Mutex<Vec<u8>>>, Arc<dyn Fn(&str) + Send + Sync>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (self.1)(&String::from_utf8_lossy(bytes));
        lock(&self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    /// The second guard is a log that takes nothing. With only one log in the process, a line that another thread is the
    /// first to write, without a log of its own, counts as unwanted by every thread from then on.
    pub(super) fn new(
        does: impl Fn(&str) + Send + Sync + 'static,
    ) -> (Self, (DefaultGuard, Dispatch)) {
        let log = Self(Arc::default(), Arc::new(does));
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(move || writer.clone())
            .finish();
        let second = Dispatch::new(NoSubscriber::new());
        (log, (set_default(subscriber), second))
    }

    /// Everything since somebody has looked.
    fn lines(&self) -> Vec<String> {
        let text = String::from_utf8(std::mem::take(&mut *lock(&self.0))).unwrap();
        text.lines().map(|line| line.trim().to_owned()).collect()
    }
}

/// The reason can repeat what a device or a person wrote, so it is not there.
#[test]
fn a_gap_is_told_once_at_warn_for_each_revision_and_again_after_a_start() {
    let (log, _guard) = Log::new(|_| {});
    let mut site = site_with(1);
    let hand = |site: &Site| {
        let hand = part(site, "drivers");
        hand.does(2, Does::Hangs);
        hand.does(3, Does::Refuses);
        vec![hand]
    };
    let first = node(&site, hand(&site));
    let takes = "INFO a subsystem runs a site revision subsystem=\"drivers\" revision=1";
    assert_eq!(log.lines(), [takes]);

    first.takes(&mut site);
    for _ in 0..3 {
        site.clock.advance(LONGEST_SILENCE);
        first.applier.step();
    }
    let gap = |level: &str, still: &str, revision: u64, runs: &str, cause: &str| {
        format!(
            "{level} a subsystem {still} take a site revision subsystem=\"drivers\" revision={revision}{runs} cause=\"{cause}\""
        )
    };
    let silent = gap("WARN", "does not", 2, " runs=1", "no_answer");
    assert_eq!(log.lines(), [silent]);
    // Why it said nothing is known now, and it is the same gap.
    first.hears(0, Err("no room"), &site);
    let refused = gap("INFO", "still does not", 2, " runs=1", "refused");
    assert_eq!(log.lines(), [refused]);

    first.takes(&mut site);
    first.offers_again(&site);
    let refused = ["WARN", "INFO"].map(|level| {
        let still = if level == "WARN" {
            "does not"
        } else {
            "still does not"
        };
        gap(level, still, 3, " runs=1", "refused")
    });
    assert_eq!(log.lines(), refused);

    drop(first);
    let hands = hand(&site);
    hands[0].does(1, Does::Panics);
    drop(node(&site, hands));
    let back = "WARN a subsystem cannot go back to a site revision subsystem=\"drivers\" revision=1 cause=\"failed\"";
    let refused = gap("WARN", "does not", 3, "", "refused");
    assert_eq!(log.lines(), [refused, back.to_owned()]);
}

/// Once for as long as it lasts, or a full disk would be a line every 10 s.
#[test]
fn a_store_that_refuses_is_told_once() {
    let (log, _guard) = Log::new(|_| {});
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    node.publishes_past_them(&mut site);
    log.lines();
    names(&site, "model_revision", "elsewhere");
    for _ in 0..3 {
        node.applier.step();
        site.clock.advance(TRY_AGAIN);
    }
    let lines = log.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    let begins = "WARN a site revision cannot be read revision=2 error=";
    assert!(lines[0].starts_with(begins), "{lines:?}");
}

/// It answers its prepare after the step has passed it over, and nobody tells. A line of the log lies between.
#[test]
fn one_that_is_free_again_before_the_step_ends_is_given_the_head_all_the_same() {
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    let asked = &node.publisher.subsystems.as_ref().unwrap()[0];
    let still = Mutex::new(asked.begins(publish::Work::Prepares).ok());
    let (log, _guard) = Log::new(move |_| drop(lock(&still).take()));
    node.publishes_past_them(&mut site);
    site.clock.advance(LONGEST_SILENCE);
    assert_eq!(node.applier.step(), Some(PREPARES));
    assert_eq!((log.lines().len(), asked.is_at_work()), (1, false));
    assert_eq!(node.part(0).given(), [1]);
}

/// There was no thread at first. That pause says nothing about the store.
#[test]
fn an_older_revision_that_cannot_be_read_is_told_also_when_the_head_had_to_wait() {
    let mut site = site_with(1);
    drop(node(&site, vec![part(&site, "points")]));
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    let hand = part(&site, "points");
    (1..3).for_each(|it| hand.does(it, Does::Refuses));
    let node = node(&site, vec![hand]);
    cannot_read_the_first(&site);
    let (log, _guard) = Log::new(|_| {});
    node.applier.offer_again();
    lock(&node.applier.work).start_one = |_, _| false;
    assert_eq!(node.applier.step(), Some(TRY_AGAIN));
    lock(&node.applier.work).start_one = start;
    site.clock.advance(TRY_AGAIN);
    node.settles(&site);
    let lines = log.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    let begins = "WARN a site revision cannot be read revision=1 error=";
    assert!(lines[1].starts_with(begins), "{lines:?}");
}

/// The newer one was told already, and it takes that now.
#[test]
fn a_late_no_to_an_older_revision_is_no_warning() {
    let (log, _guard) = Log::new(|_| {});
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    node.hands[0].does(2, Does::Hangs);
    node.takes_past_them(&mut site);
    node.takes_past_them(&mut site);
    site.clock.advance(LONGEST_SILENCE);
    node.applier.step();
    log.lines();
    node.hears(0, Err("no room"), &site);
    let lines = log.lines();
    let begins = [
        "INFO a subsystem still does not take a site revision subsystem=\"points\" revision=2 ",
        "INFO a subsystem runs a site revision subsystem=\"points\" revision=3",
    ];
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines
            .iter()
            .zip(begins)
            .all(|(it, begins)| it.starts_with(begins)),
        "{lines:?}"
    );
}
