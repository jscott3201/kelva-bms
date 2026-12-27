//! A ledger that somebody has changed, or that was damaged, while the node was away.

use std::time::Duration;

use kelva_base::store::StoreError;
use kelva_points::command::{
    ClaimState, EndCause, LedgerError, Outcome, ReleaseRefused, StartRefused,
};

use crate::support::{
    FAN, Halt, MINUTE, Node, SECOND, Site, boot, end_of, id, lasting, set, settings, turn,
};

/// The code with which a write is refused.
async fn refusal(site: &Site, node: &Node, request: kelva_points::command::WriteRequest) -> String {
    let answer = site.write(node, request).await;
    let Outcome::Refused(why) = &answer.outcome else {
        panic!("{answer:?}");
    };
    format!("{}: {}", why.rule.code(), why.text)
}

#[tokio::test(start_paused = true)]
async fn one_row_that_cannot_be_read_keeps_no_other_claim_from_its_end_and_is_left_to_a_person() {
    let (site, node) = Site::with_node().await;
    let expires = site.claim(&node, lasting(MINUTE, set("a", 20.0))).await;
    let damaged = site.claim(&node, lasting(MINUTE, turn("b", true))).await;
    assert_eq!(node.commands.unreadable_claims(), []);
    node.crash(&site).await;
    let row_of = format!("WHERE claim = '{}'", damaged.id);
    site.edit_ledger(&format!("UPDATE points_claim SET unit = 'X' {row_of}"));

    for run in ["first", "second"] {
        let node = site.start_node(boot(run, false)).await;
        let [row] = &node.commands.unreadable_claims()[..] else {
            panic!("{:?}", node.commands.unreadable_claims());
        };
        assert_eq!((row.row, row.column), (site.number_of(damaged.id), "unit"));
        assert_eq!((row.claim, row.point), (Some(damaged.id), Some(id(2))));
        site.pass(MINUTE).await;
        let over = site.look_up(&node, expires.id).await;
        assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
        assert_eq!(site.held().await, None);
        // Nobody can say that its value is the node's, and nothing new comes over it.
        assert_eq!(site.slots(FAN).await.len(), 1);
        let text = format!(
            "earlier_claim_unreadable: the claim in row {} of the ledger cannot be read, so nobody knows what \
             the node left on the point",
            row.row
        );
        let key = format!("fan-{run}");
        assert_eq!(refusal(&site, &node, turn(&key, false)).await, text);
        let unreadable = LedgerError::Unreadable {
            sequence: row.row,
            column: "unit",
        };
        // The node cannot end it, and whoever looks it up is told why.
        let refused = site.finish(node.commands.release(end_of(damaged.id))).await;
        assert_eq!(refused, Err(ReleaseRefused::NotOpen(damaged.id)));
        let commands = node.commands.clone();
        let found = site.finish(async move { commands.claim(damaged.id).await });
        assert_eq!(found.await, Err(unreadable));
        let again = site.claim(&node, set(&format!("set-{run}"), 21.0)).await;
        assert_eq!(again.outcome, Outcome::Applied);
        site.release(&node, again.id).await.unwrap();
        node.crash(&site).await;
        // The row stays as it was found.
        let row = &site.rows()[1];
        assert_eq!(row[..3], [&damaged.id.to_string(), "applied", "applied"]);
    }

    // Somebody puts the row right.
    site.edit_ledger(&format!("UPDATE points_claim SET unit = NULL {row_of}"));
    let node = site.start_node(boot("second", false)).await;
    assert_eq!(node.commands.unreadable_claims(), []);
    let over = site.look_up(&node, damaged.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Restarted));
    assert_eq!(site.slots(FAN).await, []);
}

/// What the first one left is not known any more, and what the later one wrote is.
#[tokio::test(start_paused = true)]
async fn a_claim_whose_row_before_is_gone_ends_in_time_and_its_point_is_left_to_a_person() {
    let (site, node) = Site::with_node().await;
    site.claim(&node, lasting(10 * MINUTE, set("a", 18.0)))
        .await;
    node.halt(Halt::AfterWrite);
    let later = tokio::spawn(node.commands.write(lasting(MINUTE, set("b", 21.0))));
    site.pass(3 * SECOND).await;
    node.crash(&site).await;
    later.abort();
    let deleted = site.edit_ledger("DELETE FROM points_claim WHERE state = 'over'");
    assert_eq!(deleted, 1);
    let node = site.start_node(boot("first", false)).await;
    let open = node.commands.open_claims();
    let [claim] = &open[..] else {
        panic!("{open:?}");
    };
    assert_eq!(claim.state, ClaimState::Applied);
    let [row] = &node.commands.unreadable_claims()[..] else {
        panic!("{:?}", node.commands.unreadable_claims());
    };
    assert_eq!(
        (row.row, row.column, row.claim),
        (site.number_of(claim.id), "replaces", Some(claim.id))
    );
    site.pass(MINUTE).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
    assert_eq!(site.held().await, None);
    let refused = refusal(&site, &node, set("c", 22.0)).await;
    assert!(
        refused.starts_with("earlier_claim_unreadable: "),
        "{refused}"
    );
}

/// The request may have been carried out, and to ask again with the same key never tells.
#[tokio::test(start_paused = true)]
async fn a_key_in_a_row_that_cannot_be_read_is_refused_for_good_and_a_new_one_goes_through() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 20.0)).await;
    site.release(&node, claim.id).await.unwrap();
    assert_eq!(site.edit_ledger("UPDATE points_claim SET unit = 'X'"), 1);
    let text = format!(
        "earlier_claim_unreadable: the key belongs to the claim in row {} of the ledger, which cannot be read, \
         so nobody knows whether it is for this request: a new key makes a new one",
        site.number_of(claim.id)
    );
    for _ in 0..2 {
        assert_eq!(refusal(&site, &node, set("a", 20.0)).await, text);
    }
    assert_eq!(node.commands.storage_error(), None);
    assert_eq!(site.sent(), (1, 1));
    let next = site.claim(&node, set("b", 20.0)).await;
    assert_eq!(next.outcome, Outcome::Applied);
    // Each request is in the ledger, and no key of another claim with it.
    assert_eq!(site.rows().len(), 4);
}

#[tokio::test(start_paused = true)]
async fn while_nobody_knows_the_point_of_a_claim_nothing_is_written_to_any() {
    let (site, node) = Site::with_node().await;
    let expires = site.claim(&node, lasting(MINUTE, set("a", 20.0))).await;
    let damaged = site.claim(&node, turn("b", true)).await;
    node.crash(&site).await;
    let damage = "UPDATE points_claim SET point = 'the fan' WHERE claim";
    site.edit_ledger(&format!("{damage} = '{}'", damaged.id));
    let node = site.start_node(boot("first", false)).await;
    assert_eq!(node.commands.unreadable_claims()[0].point, None);
    let text = format!(
        "earlier_claim_unreadable: the claim in row {} of the ledger cannot be read, and not even on which \
         point it is: nothing is written to any",
        site.number_of(damaged.id)
    );
    assert_eq!(refusal(&site, &node, set("c", 21.0)).await, text);
    assert_eq!(refusal(&site, &node, turn("d", false)).await, text);
    site.pass(MINUTE).await;
    let over = site.look_up(&node, expires.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
    assert_eq!(site.sent(), (2, 1));
}

#[tokio::test(start_paused = true)]
async fn no_row_gives_a_claim_more_time_than_it_was_made_for() {
    for edit in [
        "ends_boot_ns = 9223372036854775807",
        "ends_boot_ns = ends_boot_ns + 86400000000000",
    ] {
        let (site, node) = Site::with_node().await;
        let claim = site.claim(&node, lasting(MINUTE, set("a", 20.0))).await;
        node.crash(&site).await;
        site.edit_ledger(&format!("UPDATE points_claim SET {edit}"));
        let node = site.start_node(boot("first", false)).await;
        let now = site.look_up(&node, claim.id).await;
        assert_eq!(now.state, ClaimState::Applied);
        let left = site.left(&now, "first");
        assert!(left > 50 * SECOND && left < MINUTE, "{left:?}");
        site.pass(MINUTE).await;
        let over = site.look_up(&node, claim.id).await;
        assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
        assert_eq!(site.held().await, None);
    }
}

#[tokio::test(start_paused = true)]
async fn a_lease_that_the_node_never_gives_is_not_taken_from_a_row() {
    let site = Site::new().await;
    let node = site.start_node(boot("first", true)).await;
    site.claim(&node, lasting(MINUTE, set("a", 20.0))).await;
    node.crash(&site).await;
    let days = Duration::from_secs(8 * 24 * 60 * 60).as_nanos();
    site.edit_ledger(&format!("UPDATE points_claim SET length_ns = {days}"));
    let node = site.start_node(boot("second", true)).await;
    let unreadable = node.commands.unreadable_claims();
    assert_eq!((unreadable.len(), unreadable[0].column), (1, "length_ns"));
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn an_error_of_the_store_itself_refuses_the_start() {
    let (site, node) = Site::with_node().await;
    node.crash(&site).await;
    site.edit_ledger("ALTER TABLE points_claim RENAME COLUMN reason TO motive");
    let refused = site.start_node_with(settings(boot("first", false))).await;
    let shape = StartRefused::Ledger(LedgerError::Store(StoreError::OtherShape("points_claim")));
    assert_eq!(refused.err(), Some(shape));
}
