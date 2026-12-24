//! The thread of the state writer.

use std::sync::Mutex;
use std::thread;
use std::time::Instant;

use super::*;

/// Waits until `it_is_so`, however busy the machine is.
fn wait_until(it_is_so: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !it_is_so() {
        assert!(Instant::now() < end, "it never came to that");
        thread::yield_now();
    }
}

fn started(site: &Site) -> Writing {
    begun(site.writer())
}

fn begun(writer: StateWriter) -> Writing {
    let writing = writer.start(Heartbeat::default()).unwrap();
    writing.begin();
    writing
}

/// What is lost while nobody knows how a writer ended that has some of it.
fn nobody_knows(rules: usize) -> Option<Lost> {
    let why = "the state writer did not say what came of them".to_owned();
    Some(Lost {
        rules,
        may_be_stored: true,
        why,
    })
}

/// Two of the three fit into the change in which it hangs. The node gives it up and asks then, and the disk goes on later.
#[test]
fn what_a_writer_has_that_hangs_may_be_stored_and_is_stored_when_the_disk_goes_on() {
    for at in [At::TheWork, At::TheCommit, At::TheAnswer] {
        let site = Site::with_earlier([]);
        (1..=3).for_each(|number| site.captures(number, LARGE));
        let store = site.store();
        let writing = begun(site.writer_on(&store));
        let (lets_go, held) = channel::<()>();
        let (comes, came) = channel();
        let held = Mutex::new(held);
        store.put_in(at, move || {
            let _ = comes.send(());
            let _ = held.lock().unwrap().recv();
        });
        let stops = thread::spawn(move || writing.stop());
        came.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(site.captures.lost(), nobody_knows(3), "{at:?}");
        drop(lets_go);
        assert_eq!(stops.join().unwrap(), Ok(()));
        assert_eq!(site.captures.lost(), None, "{at:?}");
        assert_eq!(site.found_of(1..=3), [1, 2, 3]);
    }
}

#[test]
fn what_a_writer_had_that_died_during_the_stop_may_be_stored() {
    let site = Site::with_earlier([]);
    (1..=3).for_each(|number| site.captures(number, LARGE));
    let store = site.store();
    let writing = begun(site.writer_on(&store));
    store.put_in(At::TheAnswer, || panic!("a test wanted this panic"));
    assert_eq!(writing.stop(), Err(StateWriterDied));
    assert_eq!(site.captures.lost(), nobody_knows(3));
    assert_eq!(site.found_of(1..=3), [1, 2]);
}

#[test]
fn what_was_captured_is_stored_when_the_thread_is_told_to_stop_and_not_before() {
    let site = Site::with_earlier([2]);
    let heartbeat = Heartbeat::default();
    let mut pulse = heartbeat.pulse();
    let writing = site.writer().start(heartbeat).unwrap();
    writing.begin();
    site.captures(1, 400);
    // It goes round once a second, and shows each time that it goes on.
    for _ in 0..2 {
        wait_until_it_marks(&mut pulse);
    }
    assert!(site.found_of([1]).is_empty());
    let lost = site.captures.lost().unwrap();
    let nobody_came = Lost {
        rules: 1,
        may_be_stored: false,
        why: "no state writer came to it".to_owned(),
    };
    assert_eq!(lost, nobody_came);
    assert!(!writing.has_ended());
    assert_eq!(writing.stop(), Ok(()));
    assert_eq!(site.captures.lost(), None);
    assert_eq!(site.found_of([1]), [1]);
    assert_eq!(rows_of(&site.folder, EARLIER), 0);
}

/// Waits until the thread has marked its heartbeat since this was last asked.
fn wait_until_it_marks(pulse: &mut Pulse) {
    let end = Instant::now() + Duration::from_secs(30);
    let second = Duration::from_secs(1);
    // The first look takes what was marked before.
    let _ = pulse.look(second);
    while !pulse.look(second).is_zero() {
        assert!(Instant::now() < end, "it marks nothing");
        thread::yield_now();
    }
}

/// Given up, dropped, or never told to begin.
#[test]
fn a_writer_that_is_let_go_ends_and_stores_nothing_and_the_next_one_stores_everything() {
    let site = Site::with_earlier([]);
    site.captures(1, 400);
    let mut given_up = started(&site);
    given_up.give_up();
    wait_until(|| given_up.has_ended());
    assert_eq!(given_up.stop(), Ok(()));
    drop(started(&site));
    let never_begun = site.writer().start(Heartbeat::default()).unwrap();
    assert_eq!(never_begun.stop(), Ok(()));
    assert!(site.found_of([1]).is_empty());

    assert_eq!(started(&site).stop(), Ok(()));
    assert_eq!(site.captures.lost(), None);
    assert_eq!(site.found_of([1]), [1]);
}

#[test]
fn a_writer_that_died_says_so_and_the_next_one_stores_what_was_captured() {
    let site = Site::with_earlier([]);
    let (tells, told) = channel();
    let dies = move || panic!("a test wanted this panic, after {:?}", told.recv());
    let died = Writing {
        running: Thread::spawn("kelva-state", dies).unwrap(),
        tells: Some(tells),
        clock: site.clock.clock(),
        place: Place::default(),
    };
    died.begin();
    wait_until(|| died.has_ended());
    site.captures(1, 400);
    let died = died.stop().unwrap_err();
    assert_eq!(died.to_string(), "the state writer died of a panic");
    assert_eq!(site.captures.lost().unwrap().rules, 1);

    assert_eq!(started(&site).stop(), Ok(()));
    assert_eq!(site.captures.lost(), None);
}

/// The supervisor asks this of one that is silent. Before the stop it goes to the store only to ask for a generation, and here
/// somebody holds the lock. Whoever hangs in the thread itself is not there.
#[test]
fn a_writer_is_at_the_store_while_it_waits_there_and_not_before_and_not_after() {
    let site = Site::with_earlier([]);
    site.by_hand(NO_MORE_GENERATIONS);
    let writing = site.writer().start(Heartbeat::default()).unwrap();
    // Once its thread has begun, it can be there at any time, for a moment.
    assert!(!writing.is_at_the_store());
    let holds = Connection::open(site.folder.file()).unwrap();
    holds.execute_batch("BEGIN IMMEDIATE").unwrap();
    writing.begin();
    wait_until(|| writing.is_at_the_store());
    holds.execute_batch("ROLLBACK").unwrap();
    wait_until(|| !writing.is_at_the_store());
    assert_eq!(writing.stop(), Ok(()));
}

/// The first try fails when the writer is opened, and the next one that the store lets through comes a second later.
#[test]
fn a_writer_without_a_generation_asks_for_one_while_the_node_runs() {
    let site = Site::with_earlier([]);
    let generation = || {
        let reader = Connection::open(site.folder.file()).unwrap();
        let generation = "SELECT generation FROM base_writer WHERE part = 'state_writer'";
        let generation = reader.query_row(generation, [], |row| row.get::<_, i64>(0));
        generation.unwrap()
    };
    site.by_hand(NO_MORE_GENERATIONS);
    let writing = started(&site);
    assert_eq!(generation(), i64::MAX);
    site.by_hand(ROOM_AGAIN);
    wait_until(|| generation() == 2);
    assert_eq!(writing.stop(), Ok(()));
}
