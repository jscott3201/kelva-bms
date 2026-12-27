//! The recorder of the real process dies, and the scan thread does not wait for the next one.

use std::thread;
use std::time::{Duration, Instant};

use kelva_node::node::Part;

use crate::core_fault::{a_site_whose, now};
use crate::going_on::stop;
use crate::overrunning::a_frame;

/// The rule has a frame each five seconds. The recorder dies shortly before one, and the next recorder runs a second after
/// that at the earliest. So that frame waits in the queue, and the test sees it when somebody has taken it from there.
///
/// No frame may begin later than by half of the period, which is 2.5 s, and none may be lost. A thread that waits for four
/// seconds when the recorder is gone is later than that. A thread that only waits for its turn on a busy machine is not.
#[tokio::test(flavor = "multi_thread")]
async fn no_frame_is_late_or_lost_when_the_recorder_dies_right_before_it() {
    let site = a_site_whose(Part::Recorder.code(), "panic").await;
    let node = site.start();
    let frame = a_frame(&node);
    let shortly_before = frame + Duration::from_millis(3500);
    thread::sleep(shortly_before.saturating_duration_since(Instant::now()));
    // The recorder comes to the fault within a second.
    now(&site);
    for _ in 0..2 {
        a_frame(&node);
    }
    let log = stop(node);
    let with = |words: &str| log.iter().rfind(|line| line.contains(words));
    let late = with("how late the frames started").unwrap();
    assert!(late.ends_with(" 0 later\""), "{late}");
    assert_eq!(with("a scan thread fell behind"), None);
}
