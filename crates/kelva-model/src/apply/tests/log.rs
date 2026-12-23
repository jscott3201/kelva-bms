//! What the log says of a gap and of a revision that was taken.

use std::io::{self, Write};

use tracing::Dispatch;
use tracing::subscriber::{DefaultGuard, NoSubscriber, set_default};

use super::*;

/// What this thread logs until the guards are dropped. Everything that a step says is said on the thread that calls it.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        lock(&self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    /// The second guard is a log that takes nothing. With only one log in the process, a line that another thread is the
    /// first to write, without a log of its own, counts as unwanted by every thread from then on.
    fn new() -> (Self, (DefaultGuard, Dispatch)) {
        let log = Self::default();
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
    let (log, _guard) = Log::new();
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

    assert!(first.publishes(&mut site).is_ok());
    first.settles(&site);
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
    first.hands[0].says(Err("no room"));
    first.settles(&site);
    let refused = gap("INFO", "still does not", 2, " runs=1", "refused");
    assert_eq!(log.lines(), [refused]);

    assert!(first.publishes(&mut site).is_ok());
    first.settles(&site);
    first.applier.offer_again();
    first.settles(&site);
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
    let (log, _guard) = Log::new();
    let mut site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    node.publishes_past_them(&mut site);
    log.lines();
    by_hand(
        &site.folder,
        "ALTER TABLE model_revision RENAME TO elsewhere",
    );
    for _ in 0..3 {
        node.applier.step();
        site.clock.advance(TRY_AGAIN);
    }
    let lines = log.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    let begins = "WARN a site revision cannot be read revision=2 error=";
    assert!(lines[0].starts_with(begins), "{lines:?}");
}
