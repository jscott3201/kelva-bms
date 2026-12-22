//! A release that the device never answers: it is retried for as long as it takes, and after a day it is marked
//! for a person, also when the node or the machine starts anew in between.

use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::id::ClaimId;
use kelva_base::store::StoreError;
use kelva_points::command::{Claim, ClaimState, EndCause, LedgerError, StartRefused};
use rusqlite::Connection;

use crate::support::{Halt, MINUTE, Node, SECOND, SETPOINT, Site, boot, set, settings};
use crate::wire::INSTANCE;

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

const ENDING: ClaimState = ClaimState::Ending {
    is_abandoned: false,
};
const MARKED: ClaimState = ClaimState::Ending { is_abandoned: true };

/// A claim whose release the device does not answer, and a reading of the boot clock at which its end was
/// decided, or a moment after.
async fn stuck(site: &Site, node: &Node) -> (Claim, MonotonicTime) {
    let claim = site.claim(node, set("a", 21.0)).await;
    site.device.stop_answering();
    let ending = site.release(node, claim.id).await.unwrap();
    assert_eq!(ending.state, ENDING);
    (ending, site.now())
}

/// Lets time pass on both clocks up to `at`: all but the last minute at once, and that minute in steps, so that
/// the node runs in it.
async fn come_to(site: &Site, at: MonotonicTime) {
    let left = at.checked_duration_since(site.now()).unwrap();
    site.clock.advance(left.saturating_sub(MINUTE));
    site.pass(left.min(MINUTE)).await;
}

/// How the claim stands at `at`.
async fn state_at(site: &Site, node: &Node, claim: ClaimId, at: MonotonicTime) -> ClaimState {
    come_to(site, at).await;
    site.look_up(node, claim).await.state
}

/// The node stops 20 hours after the end was decided, and starts an hour later in the same run of the boot
/// clock. The day is the one that began with the end, not with the start (AIO-607).
#[tokio::test(start_paused = true)]
async fn a_restart_in_the_same_boot_marks_a_stuck_release_a_day_after_its_end_and_not_later() {
    let (site, node) = Site::with_node().await;
    let (claim, decided) = stuck(&site, &node).await;
    come_to(&site, decided.saturating_add(20 * HOUR)).await;
    node.crash(&site).await;
    site.clock.advance(HOUR);
    let node = site.start_node(boot("first", false)).await;
    assert_eq!(site.look_up(&node, claim.id).await.state, ENDING);

    let early = decided.saturating_add(DAY - MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, early).await, ENDING);
    let late = decided.saturating_add(DAY + MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, late).await, MARKED);
    assert!(site.look_up(&node, claim.id).await.is_recorded);
    assert_eq!(site.held().await, Some(21.0));
}

/// The node counts for 10 hours, the machine is off for 3, and starts in another run of the boot clock. The 10
/// hours count and the 3 do not: the mark comes 14 hours after the start, not 24 and not 11 (AIO-607).
#[tokio::test(start_paused = true)]
async fn a_new_boot_counts_the_time_a_stuck_release_was_under_way_before_it() {
    let (site, node) = Site::with_node().await;
    let (claim, decided) = stuck(&site, &node).await;
    come_to(&site, decided.saturating_add(10 * HOUR)).await;
    node.crash(&site).await;
    site.clock.advance(3 * HOUR);
    let node = site.start_node(boot("second", false)).await;
    let started = site.now();

    // What the node had counted and stored, at most a minute before it stopped.
    let taken_up = site.look_up(&node, claim.id).await;
    assert_eq!(taken_up.state, ENDING);
    let under_way = taken_up.under_way.unwrap();
    assert_eq!(under_way.boot.as_str(), "second");
    let spent = under_way.spent;
    assert!(
        spent <= 10 * HOUR && spent >= 10 * HOUR - 2 * MINUTE,
        "{spent:?}"
    );

    let early = started.saturating_add(14 * HOUR - 2 * MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, early).await, ENDING);
    let late = started.saturating_add(14 * HOUR + 2 * MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, late).await, MARKED);
}

/// The machine starts anew nine minutes after the end, before the node stored the count for itself. Each try
/// stored it, so what was spent up to the last try counts (AIO-607).
#[tokio::test(start_paused = true)]
async fn a_new_boot_soon_after_the_end_carries_what_the_last_try_stored() {
    let (site, node) = Site::with_node().await;
    let (claim, decided) = stuck(&site, &node).await;
    site.pass_quickly(9 * MINUTE).await;
    let tried = site.look_up(&node, claim.id).await.release_tries;
    assert!(tried >= 3, "{tried}");
    let stopped = site.now();
    node.crash(&site).await;

    let node = site.start_node(boot("second", false)).await;
    let spent = site.look_up(&node, claim.id).await.under_way.unwrap().spent;
    let most = stopped.checked_duration_since(decided).unwrap() + SECOND;
    assert!(spent >= 4 * MINUTE && spent <= most, "{spent:?}");
}

/// Another device is at the address, so the release is never tried, and nothing else stores the claim. The node
/// stores how long its end has been under way all the same, and another run of the boot clock counts on from
/// there (AIO-607).
#[tokio::test(start_paused = true)]
async fn an_end_that_is_never_tried_counts_across_a_new_boot_all_the_same() {
    let (mut site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.exchange(INSTANCE + 1).await;
    let ending = site.release(&node, claim.id).await.unwrap();
    assert_eq!(ending.state, ENDING);
    let decided = site.now();
    come_to(&site, decided.saturating_add(10 * HOUR)).await;
    let waiting = site.look_up(&node, claim.id).await;
    assert_eq!(waiting.release_tries, ending.release_tries);
    node.crash(&site).await;
    site.clock.advance(3 * HOUR);

    let node = site.start_node(boot("second", false)).await;
    let started = site.now();
    let spent = site.look_up(&node, claim.id).await.under_way.unwrap().spent;
    assert!(
        spent <= 10 * HOUR && spent >= 10 * HOUR - 2 * MINUTE,
        "{spent:?}"
    );
    let early = started.saturating_add(14 * HOUR - 2 * MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, early).await, ENDING);
    let late = started.saturating_add(14 * HOUR + 2 * MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, late).await, MARKED);
    assert_eq!(site.sent(), (1, 0));
}

/// The civil clock goes forward by a month, while the node runs, before a restart in the same run, and before a
/// start in another run with a clock that is trusted. The day is counted on the boot clock alone (AIO-607).
#[tokio::test(start_paused = true)]
async fn a_civil_clock_set_forward_marks_no_stuck_release_early() {
    let month = 30 * DAY;
    let (site, node) = Site::with_node().await;
    let (claim, decided) = stuck(&site, &node).await;
    site.clock.set_civil(site.date() + month);
    site.pass(MINUTE).await;
    assert_eq!(site.look_up(&node, claim.id).await.state, ENDING);
    node.crash(&site).await;
    site.clock.set_civil(site.date() + month);
    let node = site.start_node(boot("first", true)).await;
    assert_eq!(site.look_up(&node, claim.id).await.state, ENDING);
    site.pass(MINUTE).await;
    node.crash(&site).await;

    site.clock.set_civil(site.date() + month);
    let node = site.start_node(boot("second", true)).await;
    let started = site.now();
    let spent = site.look_up(&node, claim.id).await.under_way.unwrap().spent;
    assert!(spent < 5 * MINUTE, "{spent:?}");
    let early = started.saturating_add(DAY - 5 * MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, early).await, ENDING);
    let late = started.saturating_add(DAY);
    assert_eq!(state_at(&site, &node, claim.id, late).await, MARKED);
    assert!(started.checked_duration_since(decided).unwrap() < 10 * MINUTE);
}

/// The node loses its power as soon as it asks the device to release once more. After the start in the same
/// run it goes on trying, and the day still began with the end.
#[tokio::test(start_paused = true)]
async fn a_restart_in_the_middle_of_a_try_keeps_the_count_and_the_tries_go_on() {
    let (site, node) = Site::with_node().await;
    let (claim, decided) = stuck(&site, &node).await;
    site.pass(10 * MINUTE).await;
    let tried = site.look_up(&node, claim.id).await.release_tries;
    assert!(tried >= 2, "{tried}");
    node.halt(Halt::BeforeRelease);
    let tries = || {
        let open = node.commands.open_claims();
        open.iter()
            .map(|claim| claim.release_tries)
            .max()
            .unwrap_or_default()
    };
    site.pass_until(SECOND, || tries() > tried).await;
    node.crash(&site).await;
    let sent = site.sent();

    let node = site.start_node(boot("first", false)).await;
    site.pass(10 * MINUTE).await;
    let ending = site.look_up(&node, claim.id).await;
    assert_eq!(ending.state, ENDING);
    assert!(ending.release_tries > tried + 1, "{ending:?}");
    let early = decided.saturating_add(DAY - MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, early).await, ENDING);
    let late = decided.saturating_add(DAY + MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, late).await, MARKED);
    // Nothing reached the device all that time.
    assert_eq!(site.held().await, Some(21.0));
    assert_eq!(site.sent().0, sent.0);
}

/// The mark is for a person and ends nothing: the node goes on trying, and the claim is over once the device
/// has released its slot.
#[tokio::test(start_paused = true)]
async fn the_tries_go_on_after_the_mark_until_the_device_answers() {
    let (site, node) = Site::with_node().await;
    let (claim, decided) = stuck(&site, &node).await;
    let late = decided.saturating_add(DAY + MINUTE);
    assert_eq!(state_at(&site, &node, claim.id, late).await, MARKED);
    let tried = site.look_up(&node, claim.id).await.release_tries;
    site.pass(15 * MINUTE).await;
    let marked = site.look_up(&node, claim.id).await;
    assert_eq!(marked.state, MARKED);
    assert!(marked.release_tries > tried, "{marked:?}");

    site.device.resume_answering();
    let is_over = || node.commands.open_claims().is_empty();
    site.pass_until(SECOND, is_over).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.held().await, None);
    assert_eq!(site.slots(SETPOINT).await, []);
}

/// The table as the node made it before it counted ends across starts, for one claim that was to end.
const TABLE_BEFORE: &str = "\
CREATE TABLE points_claim (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    claim TEXT NOT NULL,
    request_key TEXT,
    writer_kind TEXT NOT NULL CHECK (writer_kind IN ('person_as_named')),
    writer TEXT NOT NULL,
    point TEXT NOT NULL,
    level TEXT NOT NULL,
    value TEXT NOT NULL,
    unit TEXT,
    scale TEXT,
    reason TEXT NOT NULL,
    asked_length_ns INTEGER,
    asked_end_utc_us INTEGER,
    made_utc_us INTEGER NOT NULL,
    made_boot_ns INTEGER NOT NULL,
    made_in_boot TEXT NOT NULL,
    clock_trusted INTEGER NOT NULL CHECK (clock_trusted IN (0, 1)),
    slot INTEGER CHECK (slot BETWEEN 1 AND 16),
    place TEXT,
    sent_value TEXT,
    length_ns INTEGER,
    ends_boot_ns INTEGER,
    ends_in_boot TEXT,
    ends_utc_us INTEGER,
    replaces TEXT,
    outcome TEXT NOT NULL
        CHECK (outcome IN ('unknown', 'applied', 'shadowed', 'refused', 'failed')),
    outcome_shadowed_by INTEGER,
    outcome_code TEXT,
    outcome_text TEXT,
    state TEXT NOT NULL CHECK (state IN
        ('pending', 'applied', 'shadowed', 'unconfirmed', 'ending', 'over', 'refused')),
    state_shadowed_by INTEGER,
    abandoned INTEGER NOT NULL CHECK (abandoned IN (0, 1)),
    write_sent TEXT NOT NULL CHECK (write_sent IN ('no', 'yes', 'unknown')),
    write_answer TEXT,
    write_error TEXT,
    write_before TEXT,
    write_after TEXT,
    write_in_control INTEGER,
    ending_cause TEXT,
    ending_utc_us INTEGER,
    ending_by TEXT,
    ending_reason TEXT,
    release_sent TEXT NOT NULL CHECK (release_sent IN ('no', 'yes', 'unknown')),
    release_answer TEXT,
    release_error TEXT,
    release_before TEXT,
    release_after TEXT,
    release_in_control INTEGER,
    release_tries INTEGER NOT NULL,
    over_cause TEXT,
    over_utc_us INTEGER,
    CHECK ((state = 'refused') = (outcome = 'refused')),
    CHECK ((state = 'over') = (over_cause IS NOT NULL)),
    CHECK (state NOT IN ('pending', 'applied', 'shadowed', 'unconfirmed', 'ending')
        OR (slot IS NOT NULL AND place IS NOT NULL AND sent_value IS NOT NULL
            AND ends_boot_ns IS NOT NULL AND ends_in_boot IS NOT NULL)),
    CHECK (state <> 'ending' OR ending_cause IS NOT NULL)
) STRICT";

/// The ledger of a node that has a claim to end is made over into the table from before the count: the same
/// rows and indexes, without the three columns. It is refused as a whole at the start, and nothing is sent. The
/// node never takes up an end without its count (AGENTS.md rule 10).
#[tokio::test(start_paused = true)]
async fn a_ledger_from_before_the_count_is_refused_and_nothing_is_sent() {
    let (site, node) = Site::with_node().await;
    let (claim, _) = stuck(&site, &node).await;
    node.crash(&site).await;
    let sent = site.sent();
    let file = Connection::open(site.folder.file()).unwrap();
    let indexes =
        "SELECT sql FROM sqlite_master WHERE type = 'index' AND tbl_name = 'points_claim'";
    let mut statement = file.prepare(indexes).unwrap();
    let indexes = statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap();
    let indexes: Vec<_> = indexes.map(Result::unwrap).collect();
    drop(statement);
    assert_eq!(indexes.len(), 3);
    let columns: Vec<_> = TABLE_BEFORE
        .lines()
        .filter_map(|line| Some(line.strip_prefix("    ")?.split_once(' ')?.0))
        .filter(|name| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        })
        .collect();
    assert_eq!(columns.len(), 51);
    let columns = columns.join(", ");
    file.execute_batch(&format!(
        "ALTER TABLE points_claim RENAME TO points_claim_now;
        {TABLE_BEFORE};
        INSERT INTO points_claim ({columns}) SELECT {columns} FROM points_claim_now;
        DROP TABLE points_claim_now;
        {};",
        indexes.join(";\n")
    ))
    .unwrap();
    drop(file);

    let refused = site.start_node_with(settings(boot("first", false))).await;
    let shape = StartRefused::Ledger(LedgerError::Store(StoreError::OtherShape("points_claim")));
    assert_eq!(refused.err(), Some(shape));
    assert_eq!(site.sent(), sent);
    let [row] = &site.rows()[..] else {
        panic!("{:?}", site.rows());
    };
    assert_eq!(row[..2], [claim.id.to_string(), "ending".to_owned()]);
}

/// The table refuses an end without its count, and a count without an end. A row that has one of them all the
/// same, because somebody turned the checks off, is listed for a person, and nothing is written to its point.
#[tokio::test(start_paused = true)]
async fn an_end_and_its_count_that_do_not_agree_are_refused_by_the_table_and_listed_if_they_are_there()
 {
    let all = "ending_spent_ns = NULL, ending_seen_boot_ns = NULL, ending_seen_in_boot = NULL";
    let count = "ending_spent_ns = 5, ending_seen_boot_ns = 5, ending_seen_in_boot = 'first'";
    let cases = [
        (
            "an end without one part of its count",
            true,
            "ending_spent_ns = NULL",
            "ending_spent_ns",
        ),
        (
            "an end without another part",
            true,
            "ending_seen_in_boot = NULL",
            "ending_seen_in_boot",
        ),
        ("an end without any count", true, all, "ending_spent_ns"),
        ("a count without an end", false, count, "ending_spent_ns"),
    ];
    for (case, is_ending, edit, column) in cases {
        let (site, node) = Site::with_node().await;
        let claim = if is_ending {
            stuck(&site, &node).await.0
        } else {
            site.claim(&node, set("a", 21.0)).await
        };
        assert_eq!(claim.ending.is_some(), is_ending, "{case}");
        node.crash(&site).await;
        let sent = site.sent();
        let file = Connection::open(site.folder.file()).unwrap();
        let edit = format!("UPDATE points_claim SET {edit}");
        assert!(file.execute(&edit, []).is_err(), "{case}");
        file.execute_batch(&format!("PRAGMA ignore_check_constraints = ON; {edit}"))
            .unwrap();
        drop(file);

        site.device.resume_answering();
        let node = site.start_node(boot("first", false)).await;
        let unreadable = node.commands.unreadable_claims();
        let read = unreadable.iter().map(|row| (row.claim, row.column));
        assert_eq!(
            read.collect::<Vec<_>>(),
            [(Some(claim.id), column)],
            "{case}"
        );
        assert_eq!(node.commands.open_claims(), [], "{case}");
        site.pass(5 * MINUTE).await;
        assert_eq!(site.held().await, Some(21.0), "{case}");
        assert_eq!(site.sent(), sent, "{case}");
    }
}
