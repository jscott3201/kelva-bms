//! An end that is not in order.

use std::thread;
use std::time::{Duration, Instant};

use rustix::process::Signal;

use crate::site::{LONG, PAUSE, Site};

/// A program around the node may pass on a signal that the terminal has sent to both.
#[tokio::test(flavor = "multi_thread")]
async fn two_signals_within_a_second_are_one() {
    let site = Site::new().await;
    let mut node = site.start();
    node.turn_on_the_fan();
    // So that the node is still at the release when the second one comes.
    site.device.answer_after(Duration::from_millis(300));
    node.signal(Signal::INT);
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert_eq!(
        node.lines_with("told to stop again within a second").len(),
        1
    );
    assert!(!site.fan_is_held().await);
}

/// The first signal waits for a device that does not answer. A later one does not, and the ledger has the claim.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_signal_ends_the_node_at_once() {
    let site = Site::new().await;
    let mut node = site.start();
    node.turn_on_the_fan();
    site.device.stop_answering();
    let began = Instant::now();
    node.signal(Signal::TERM);
    node.until_line("stopped part=event recorder");
    while !node.has_ended() {
        assert!(began.elapsed() < LONG, "it still runs: {:#?}", node.log);
        node.signal(Signal::INT);
        thread::sleep(PAUSE);
    }
    assert!(began.elapsed() >= Duration::from_secs(1));
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let told = node.lines_with("told to stop a second time");
    assert!(told.len() == 1 && told[0].contains("SIGINT"), "{told:?}");
    // The release of the claim was still going on.
    let released = "part=command authority before=running after=stopping";
    assert_eq!(node.lines_with(released).len(), 1);
    assert!(node.lines_with("stopped part=command authority").is_empty());
    assert!(node.lines_with("the node has stopped").is_empty());

    site.device.resume_answering();
    assert!(site.fan_is_held().await);
    let mut node = site.start();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(!site.fan_is_held().await);
}

/// Somebody killed the node before, and its value is on the fan. Another program keeps the store to itself while the next
/// node starts, so the signal comes before that one has read its ledger. It must not say that nothing is left.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_is_stopped_before_it_read_its_ledger_does_not_end_with_0() {
    let site = Site::after_a_kill().await;
    let other = rusqlite::Connection::open(site.store()).unwrap();
    // Without the first one other programs could still read the store, and the node would open it.
    let to_itself = "PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE";
    other.execute_batch(to_itself).unwrap();
    let mut node = site.launch();
    node.until_line("the node starts");
    node.signal(Signal::TERM);
    node.until_line("told to stop");
    // The start has not been told yet when that line is there. It has been when the node gets to the next signal, and
    // when it has ended, which it does at once if it did not get as far as the store.
    node.signal(Signal::HUP);
    node.until_line_or_end("told to stop again");
    assert!(node.lines_with("after=running").is_empty());
    drop(other);
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let last = node.log.last().unwrap();
    let words = "ERROR the node has stopped before it read its ledger was_asked=true parts_in_order=true \
                 claims_left=\"not known\"";
    assert!(last.ends_with(words), "{last}");
    assert!(site.fan_is_held().await);

    let mut node = site.start();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(!site.fan_is_held().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_leaves_a_value_on_the_equipment_does_not_end_with_0() {
    let site = Site::after_a_kill().await;
    let store = rusqlite::Connection::open(site.store()).unwrap();
    let spoil = "PRAGMA ignore_check_constraints = ON; UPDATE points_claim SET value = 'nonsense'";
    store.execute_batch(spoil).unwrap();
    drop(store);
    let mut node = site.start();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let last = node.log.last().unwrap();
    let words = "ERROR the node has stopped, and not as it should was_asked=true parts_in_order=true \
                 claims_left=1 unrecorded=0";
    assert!(last.ends_with(words), "{last}");
    assert!(site.fan_is_held().await);
}

/// The second program is started like one that is to go on without its terminal: it ignores the signal, until the node
/// says otherwise.
#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_that_closes_stops_the_node_in_order() {
    let site = Site::new().await;
    let through_a_shell = site.command_in_a_shell("trap '' HUP");
    for command in [site.command(), through_a_shell] {
        let mut node = site.start_by(command);
        node.turn_on_the_fan();
        node.signal(Signal::HUP);
        assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
        assert_eq!(node.lines_with("told to stop signal=\"SIGHUP\"").len(), 1);
        assert!(!site.fan_is_held().await);
    }
}

/// Whoever reads the log may stop reading, such as a terminal that is paused. The equipment must not notice.
#[tokio::test(flavor = "multi_thread")]
async fn while_the_log_takes_no_line_a_write_a_release_and_the_stop_take_as_long_as_before() {
    /// Each of them takes a part of a second. The process waits a second more for its last lines.
    const SOON: Duration = Duration::from_secs(10);
    let site = Site::new().await;
    let (mut node, stuck) = site.launch_with_a_log_that_gets_stuck();
    let took = |began: Instant| assert!(began.elapsed() < SOON, "{:?}", began.elapsed());
    for key in ["one", "two", "three"] {
        let began = Instant::now();
        let claim = node.turn_on_the_fan_once(key);
        assert!(site.fan_is_held().await);
        let (status, released) = node.release(&claim);
        assert_eq!(status, 200, "{released}");
        assert!(site.fans_slot_is_empty().await);
        took(began);
    }
    node.turn_on_the_fan_once("four");
    assert!(site.fan_is_held().await);
    let began = Instant::now();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(SOON), Some(0));
    took(began);
    assert!(site.fans_slot_is_empty().await);
    assert!(stuck.has_stayed_full());
}

/// Somebody presses Ctrl+C and closes the terminal while the node is still at its releases. That is no second signal,
/// however late it comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_that_closes_during_the_stop_does_not_cut_it_short() {
    let site = Site::new().await;
    let mut node = site.start();
    node.turn_on_the_fan();
    // One release takes several requests, and each of them this long.
    site.device.answer_after(Duration::from_secs(1));
    let began = Instant::now();
    node.signal(Signal::INT);
    node.until_line("told to stop");
    // Past the second in which any signal would belong to the first.
    while node
        .lines_with("told to stop again, and the stop goes on")
        .is_empty()
    {
        assert!(began.elapsed() < LONG, "{:#?}", node.log);
        node.signal(Signal::HUP);
        node.until_line("told to stop again");
        thread::sleep(PAUSE);
    }
    assert!(began.elapsed() >= Duration::from_secs(1));
    site.device.answer_after(Duration::ZERO);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(node.lines_with("a second time").is_empty());
    assert!(!site.fan_is_held().await);
}
