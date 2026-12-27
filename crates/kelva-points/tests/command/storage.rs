//! A disk that fails, at each place where the ledger is written.

use std::fs;

use kelva_base::store::StoreError;
use kelva_points::command::{Claim, ClaimState, EndCause, Outcome, Sent};

use rusqlite::Connection;

use crate::support::{MINUTE, SECOND, Site, boot, lasting, set, turn};

#[tokio::test(start_paused = true)]
async fn a_claim_that_cannot_be_stored_is_refused_and_nothing_is_sent() {
    let (site, node) = Site::with_node().await;
    let held = site.claim(&node, set("a", 20.0)).await;
    site.take_file_away();
    // Another file in its place is not taken for it.
    fs::write(site.folder.file(), "another file").unwrap();
    let answer = site.write(&node, turn("b", true)).await;
    let Outcome::Refused(why) = &answer.outcome else {
        panic!("{answer:?}");
    };
    assert_eq!(why.rule.code(), "storage_failed");
    assert_eq!(answer.sent, Sent::No);
    // A later write on a claim that is in force leaves that one as it was.
    let answer = site.write(&node, set("c", 22.0)).await;
    assert!(matches!(answer.outcome, Outcome::Refused(_)));
    assert_eq!(site.held().await, Some(20.0));
    let open = node.commands.open_claims();
    assert_eq!(open.len(), 1);
    assert_eq!((open[0].id, open[0].state), (held.id, ClaimState::Applied));
    assert!(!open[0].is_recorded);
    assert_eq!(node.commands.storage_error(), Some(StoreError::Gone));
    assert_eq!(site.sent(), (1, 0));
    let other = fs::read(site.folder.file()).unwrap();
    assert_eq!(other, b"another file");

    fs::remove_file(site.folder.file()).unwrap();
    site.bring_file_back(Some(&node)).await;
    assert_eq!(node.commands.storage_error(), None);
    assert!(node.commands.open_claims()[0].is_recorded);
    // The key is free for the same request, which can be carried out now.
    let answer = site.write(&node, turn("b", true)).await;
    assert_eq!(answer.outcome, Outcome::Applied);
    assert_eq!(site.sent(), (2, 0));
}

/// Another process that writes for longer than a command waits. The disk did not fail, so nothing is left alone after it.
#[tokio::test(start_paused = true)]
async fn a_claim_that_finds_the_store_busy_is_sent_nowhere_and_a_release_goes_ahead_without_the_store()
 {
    let (site, node) = Site::with_node().await;
    let held = site.claim(&node, set("a", 20.0)).await;
    let other = Connection::open(site.folder.file()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    site.wire.storage_fails(true);
    let answer = site.write(&node, turn("b", true)).await;
    let Outcome::Refused(why) = &answer.outcome else {
        panic!("{answer:?}");
    };
    assert_eq!(why.rule.code(), "storage_failed");
    assert_eq!(why.try_again_in, Some(SECOND));
    assert_eq!(answer.sent, Sent::No);
    assert_eq!(node.commands.storage_error(), Some(StoreError::Busy));
    // The wait is for that answer alone.
    let kept = answer.claim.unwrap().id;
    let kept = node.commands.claim(kept).await.unwrap().unwrap();
    assert!(
        matches!(&kept.outcome, Outcome::Refused(why) if why.try_again_in.is_none()),
        "{kept:?}"
    );
    let over = site.release(&node, held.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert!(!over.is_recorded);
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (1, 1));

    // The next one is tried at once, and stores what waits with it.
    other.execute_batch("ROLLBACK").unwrap();
    let answer = site.write(&node, turn("b", true)).await;
    assert_eq!(answer.outcome, Outcome::Applied);
    assert_eq!(node.commands.storage_error(), None);
    assert_eq!(site.sent(), (2, 1));
    let rows = site.rows().into_iter();
    let states: Vec<_> = rows.map(|[_, state, ..]| state).collect();
    assert_eq!(states, ["over", "refused", "applied"]);
}

/// The ledger was as it should be at the start. A value that is held is let go all the same.
#[tokio::test(start_paused = true)]
async fn a_ledger_that_is_altered_while_the_node_runs_is_named_and_takes_no_new_claim() {
    let (site, node) = Site::with_node().await;
    let held = site.claim(&node, set("a", 20.0)).await;
    let other = Connection::open(site.folder.file()).unwrap();
    let alters = "ALTER TABLE points_claim RENAME COLUMN reason TO note";
    other.execute_batch(alters).unwrap();
    let answer = site.write(&node, turn("b", true)).await;
    let Outcome::Refused(why) = &answer.outcome else {
        panic!("{answer:?}");
    };
    assert_eq!(why.rule.code(), "storage_failed");
    assert_eq!(why.altered_table, Some("points_claim"));
    assert_eq!(answer.sent, Sent::No);
    // The name is for that answer alone, also while the ledger does not have the claim.
    let id = answer.claim.as_ref().unwrap().id;
    let kept = node.commands.claim(id).await.unwrap().unwrap();
    assert!(
        matches!(&kept.outcome, Outcome::Refused(why) if why.altered_table.is_none()),
        "{kept:?}"
    );
    let altered = StoreError::OtherShape("points_claim");
    assert_eq!(node.commands.storage_error(), Some(altered));
    site.wire.storage_fails(true);
    let over = site.release(&node, held.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.held().await, None);
}

/// From here on the last step of every change of the claims fails, after which nobody can know whether it is
/// stored. SQLite looks only then at what such a reference points to.
const FAIL_AT_THE_END: &str = "\
    CREATE TABLE one (x INTEGER PRIMARY KEY); \
    CREATE TABLE two (x REFERENCES one (x) DEFERRABLE INITIALLY DEFERRED); \
    CREATE TRIGGER made AFTER INSERT ON points_claim BEGIN INSERT INTO two VALUES (7); END; \
    CREATE TRIGGER changed AFTER UPDATE ON points_claim BEGIN INSERT INTO two VALUES (7); END";

#[tokio::test(start_paused = true)]
async fn a_claim_of_which_nobody_knows_whether_it_is_stored_is_not_sent_and_can_be_asked_for_again()
{
    let (site, node) = Site::with_node().await;
    let held = site.claim(&node, set("a", 20.0)).await;
    let other = Connection::open(site.folder.file()).unwrap();
    other.execute_batch(FAIL_AT_THE_END).unwrap();
    // The second one comes in the pause after the first, and is not even tried.
    for (request, code) in [
        (set("b", 22.0), "storage_not_known"),
        (turn("c", true), "storage_failed"),
    ] {
        let answer = site.write(&node, request).await;
        let Outcome::Refused(why) = &answer.outcome else {
            panic!("{answer:?}");
        };
        assert_eq!(why.rule.code(), code);
        assert_eq!(answer.sent, Sent::No);
        assert!(!answer.claim.unwrap().is_recorded);
    }
    assert!(node.commands.storage_error().is_some());
    assert_eq!(site.sent(), (1, 0));
    // The claim that was in force still is, and its end needs no disk.
    site.wire.storage_fails(true);
    let open = node.commands.open_claims();
    assert_eq!((open.len(), open[0].id), (1, held.id));
    let over = site.release(&node, held.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.held().await, None);

    other
        .execute_batch("DROP TRIGGER made; DROP TRIGGER changed")
        .unwrap();
    site.pass(2 * SECOND).await;
    site.wire.storage_fails(false);
    assert_eq!(node.commands.storage_error(), None);
    let answer = site.write(&node, set("b", 22.0)).await;
    assert_eq!(answer.outcome, Outcome::Applied);
    assert_eq!(site.sent(), (2, 1));
    let states: Vec<_> = site
        .rows()
        .into_iter()
        .map(|[_, state, ..]| state)
        .collect();
    assert_eq!(states, ["over", "refused", "refused", "applied"]);
}

#[tokio::test(start_paused = true)]
async fn an_outcome_that_cannot_be_stored_is_told_with_a_sign_and_stored_later() {
    let (site, mut node) = Site::with_node().await;
    site.device.answer_after(SECOND / 2);
    let answer = tokio::spawn(node.commands.write(set("a", 21.0)));
    site.pass_until(SECOND / 10, || site.sent().0 > 0).await;
    site.take_file_away();
    let answer = site.finish(answer).await.unwrap();
    assert_eq!(answer.outcome, Outcome::Applied);
    let claim = answer.claim.unwrap();
    assert!(!claim.is_recorded);
    let id = claim.id.to_string();
    let row = |state: &str, outcome: &str| [&id, state, outcome, ""].map(str::to_owned);
    assert_eq!(site.rows(), [row("pending", "unknown")]);
    site.bring_file_back(Some(&node)).await;
    assert_eq!(site.rows(), [row("applied", "applied")]);
    assert!(site.look_up(&node, claim.id).await.is_recorded);

    // The node loses its power while the disk does not work, and has to hear again of a loss of time.
    let ends = claim.hold.as_ref().unwrap().ends;
    let deadline = |claim: &Claim| claim.hold.as_ref().unwrap().ends;
    for is_stored in [false, true] {
        site.take_file_away();
        let commands = node.commands.clone();
        let lost = site.finish(async move { commands.time_was_lost(MINUTE).await });
        lost.await.unwrap();
        let sooner = deadline(&site.look_up(&node, claim.id).await);
        assert_eq!(ends.checked_duration_since(sooner), Some(MINUTE));
        if is_stored {
            site.bring_file_back(Some(&node)).await;
            site.take_file_away();
        }
        node.crash(&site).await;
        site.bring_file_back(None).await;
        node = site.start_node(boot("first", false)).await;
        // The slot of the other point may be read first.
        site.pass(SECOND).await;
        let now = site.look_up(&node, claim.id).await;
        assert_eq!(now.state, ClaimState::Applied);
        // What was only in its memory is gone with it, and has to be told again.
        let expected = if is_stored { sooner } else { ends };
        assert_eq!(deadline(&now), expected);
    }
    assert_eq!(site.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_file_that_goes_while_nothing_happens_shows_within_a_minute_and_so_does_its_return() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.pass(5 * SECOND).await;
    site.take_file_away();
    site.pass(MINUTE).await;
    assert_eq!(node.commands.storage_error(), Some(StoreError::Gone));
    // What is open is on the disk that is gone.
    assert!(site.look_up(&node, claim.id).await.is_recorded);
    site.bring_file_back(None).await;
    site.pass(MINUTE).await;
    assert_eq!(node.commands.storage_error(), None);
}

#[tokio::test(start_paused = true)]
async fn ends_come_without_the_disk_and_are_stored_when_it_is_back() {
    let (site, node) = Site::with_node().await;
    let expires = site.claim(&node, lasting(MINUTE, set("a", 21.0))).await;
    let released = site.claim(&node, turn("b", true)).await;
    site.take_file_away();
    let over = site.release(&node, released.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert!(!over.is_recorded);
    site.pass(MINUTE + SECOND).await;
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (2, 2));
    assert_eq!(node.commands.open_claims(), []);
    // The ledger has them in force still, and the node says that it could not store it.
    let states = |site: &Site| -> Vec<String> {
        let rows = site.rows().into_iter();
        rows.map(|[_, state, _, _]| state).collect()
    };
    assert_eq!(states(&site), ["applied", "applied"]);
    assert_eq!(node.commands.storage_error(), Some(StoreError::Gone));
    let shown = site.look_up(&node, expires.id).await;
    assert_eq!(shown.state, ClaimState::Over(EndCause::Expired));
    assert!(!shown.is_recorded);

    site.bring_file_back(Some(&node)).await;
    assert_eq!(states(&site), ["over", "over"]);
    assert_eq!(node.commands.storage_error(), None);
    assert!(site.look_up(&node, expires.id).await.is_recorded);
}

/// Whoever stops the node has to know this. The claim is over, so it is not among the open ones, and the store has it
/// as one that is in force.
#[tokio::test(start_paused = true)]
async fn a_claim_that_is_over_is_listed_until_the_disk_has_its_end() {
    let (site, node) = Site::with_node().await;
    let held = site.claim(&node, set("a", 20.0)).await;
    assert_eq!(node.commands.unrecorded_claims(), []);
    site.take_file_away();
    let over = site.release(&node, held.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(node.commands.unrecorded_claims(), [over]);

    site.bring_file_back(Some(&node)).await;
    assert_eq!(node.commands.unrecorded_claims(), []);
    assert_eq!(site.rows()[0][1], "over");
}

#[tokio::test(start_paused = true)]
async fn a_crash_before_an_end_could_be_stored_is_put_right_by_the_slot() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.take_file_away();
    let over = site.release(&node, claim.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    node.crash(&site).await;
    site.bring_file_back(None).await;
    let node = site.start_node(boot("first", false)).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Lost));
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (1, 1));
}
