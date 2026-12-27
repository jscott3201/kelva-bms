//! The looks of a scan thread, and what the supervisor does with the clock meanwhile and after them.

use std::thread;

use super::*;

/// The next look that has the entries is that of the supervisor a second later, or the one at the end of the stop.
#[test]
fn what_a_scan_thread_finds_is_told_once_by_it_and_stored_once_by_the_next_look_with_the_entries() {
    let ways: [fn(&mut Watch, &mut Option<Entries>); 2] = [Watch::look, Watch::look_at_the_end];
    for looks in ways {
        let site = Site::new();
        let Process {
            clock,
            mut watch,
            mut entries,
            mut by_hand,
        } = site.start("first");
        let (tell, told) = channel();
        watch.on_time_lost(move |before, after| tell.send((before, after)).unwrap());
        let trust = watch.trust();
        let mut follower = trust.follow();
        let watch = SharedWatch::of(watch);
        clock.advance(MINUTE);
        let before = clock.clock().now();
        set_by(&clock, 10);
        site.system.says(true);
        let on_a_scan_thread = watch.clone();
        let looked = thread::spawn(move || on_a_scan_thread.look_after_the_frames());
        assert!(looked.join().unwrap());

        // The step and the trust, and it is the thread that has told of them.
        assert_eq!(told.try_iter().count(), 1);
        assert_eq!(follower.take().0.len(), 2);
        assert_eq!(trust.now().reason, TrustReason::Synchronised);
        assert!(by_hand.store_next().is_none());

        clock.advance(SECOND);
        assert!(watch.try_with(|watch| looks(watch, &mut entries)).is_some());
        while by_hand.store_next().is_some() {}
        assert_eq!((told.try_iter().count(), follower.take().0.len()), (0, 0));
        let [step] = &site.bodies(STEPPED)[..] else {
            panic!("one entry has the step")
        };
        assert_eq!(step["amount_ms"], 10_000);
        let found = before.civil().duration_since(UNIX_EPOCH).unwrap() + 10 * SECOND;
        let found = u64::try_from(found.as_micros()).unwrap();
        assert_eq!(step["found_at"]["utc_us"], json!(found));
        assert_eq!(site.reasons()[1][1], json!("synchronised"));
    }
}

/// The step is there when the kernel is asked, and nobody has compared the clocks yet.
#[test]
fn while_a_scan_thread_looks_nobody_waits_for_it_and_the_last_answer_holds() {
    let site = Site::new();
    site.system.says(true);
    let node = site.start("first");
    let trust = node.watch.trust();
    let watch = SharedWatch::of(node.watch);
    let (lets_go, held) = channel::<()>();
    let (comes, came) = channel();
    set_by(&site.clock, 10);
    site.system.says(false);
    site.system.after_an_answer(move || {
        comes.send(()).unwrap();
        let _ = held.recv();
    });
    let on_a_scan_thread = watch.clone();
    let looked = thread::spawn(move || on_a_scan_thread.look_after_the_frames());
    came.recv().unwrap();
    assert!(watch.try_with(|_| ()).is_none());
    assert_eq!(trust.now().reason, TrustReason::Synchronised);

    drop(lets_go);
    assert!(looked.join().unwrap());
    assert_eq!(trust.now().reason, TrustReason::Stepped);
    assert!(watch.try_with(|_| ()).is_some());
}

/// The supervisor is at its look, and the time is lost after it has read the clocks. Its own look is over in no time.
#[test]
fn a_scan_thread_that_comes_during_a_look_of_the_supervisor_waits_for_that_and_then_looks_itself() {
    let site = Site::new();
    let mut node = site.start("first");
    let (tell, told) = channel();
    node.watch
        .on_time_lost(move |before, after| tell.send((before, after)).unwrap());
    let watch = SharedWatch::of(node.watch);
    let on_a_scan_thread = watch.clone();
    let looks = watch.try_with(|watch| {
        watch.look(&mut node.entries);
        set_by(&site.clock, 10);
        let looks = thread::spawn(move || on_a_scan_thread.look_after_the_frames());
        // One that does not wait would be done after a few of these. One that does never is.
        for _ in 0..1000 {
            assert!(!looks.is_finished());
            thread::yield_now();
        }
        looks
    });
    assert!(looks.unwrap().join().unwrap());
    assert_eq!(told.try_iter().count(), 1);
}

/// The look has found the step, and panics before it has told everybody. Another one would find none.
#[test]
fn after_a_look_that_panicked_nobody_looks_any_more_and_the_next_process_finds_the_step() {
    let site = Site::new();
    let mut node = site.start("first");
    node.watch.on_time_lost(|_, _| panic!("this look panics"));
    let trust = node.watch.trust();
    let watch = SharedWatch::of(node.watch);
    set_by(&site.clock, 10);
    let on_a_scan_thread = watch.clone();
    let looked = thread::spawn(move || on_a_scan_thread.look_after_the_frames());
    assert!(looked.join().is_err());
    for _ in 0..2 {
        assert!(!watch.look_after_the_frames());
        assert!(watch.try_with(|_| ()).is_none());
    }
    assert_eq!(trust.now().reason, TrustReason::NoBatteryBackedClock);
    drop((node.entries, node.by_hand));
    assert_eq!(site.bodies(STEPPED).len(), 0);
    drop(site.start("first"));
    let [step] = &site.bodies(STEPPED)[..] else {
        panic!("one entry has the step")
    };
    assert_eq!(step["reason"], "while_the_node_was_down");
}
