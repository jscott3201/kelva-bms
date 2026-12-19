//! The bounded way out.

use std::num::NonZeroUsize;
use std::sync::mpsc::TryRecvError;

use kelva_runtime::sink::{FrameSink, frame_queue};

use crate::support::Fan;

#[test]
fn a_full_queue_drops_the_new_record_and_counts_it_and_nobody_waits() {
    let (mut queue, frames) = frame_queue(NonZeroUsize::new(2).unwrap());
    let status = queue.status();
    let mut fan = Fan::new();
    // Nobody receives. This test would not end if the queue made its sender wait.
    for _ in 0..5 {
        queue.deliver(fan.frame(true, true));
    }
    assert_eq!((frames.dropped(), status.dropped()), (3, 3));
    assert_eq!(frames.status().dropped(), 3);
    assert_eq!(status.dropped_at_end(), 3);
    assert!(!status.receiver_is_gone());
    for number in [0, 1] {
        assert_eq!(frames.try_recv().unwrap().number, number);
    }
    assert_eq!(frames.try_recv(), Err(TryRecvError::Empty));

    // There is room again. The number shows that records are missing.
    let next = fan.frame(true, true);
    assert_eq!((next.number, next.skipped), (5, 0));
    queue.deliver(next.clone());
    assert_eq!(frames.recv(), Ok(next));
    // The record that got in tells of those before it.
    assert_eq!((frames.dropped(), status.dropped_at_end()), (3, 0));
}

#[test]
fn a_queue_that_nobody_receives_from_any_more_does_not_stop_the_sender_and_says_so() {
    let (mut queue, frames) = frame_queue(NonZeroUsize::MIN);
    let status = queue.status();
    assert!(!status.receiver_is_gone());
    let of_receiver = frames.status();
    drop(frames);
    let mut fan = Fan::new();
    for dropped in 1..=3 {
        queue.deliver(fan.frame(true, true));
        assert_eq!(
            (status.receiver_is_gone(), status.dropped()),
            (true, dropped)
        );
    }
    // It can still be asked when the thread took the queue down with it.
    drop(queue);
    assert_eq!((status.receiver_is_gone(), status.dropped()), (true, 3));
    assert!(of_receiver.receiver_is_gone());
    assert_eq!(of_receiver.dropped(), 3);
}

#[test]
fn a_queue_whose_sender_is_gone_gives_what_it_holds_and_then_says_that_it_is_closed() {
    let (mut queue, frames) = frame_queue(NonZeroUsize::MIN);
    queue.deliver(Fan::new().frame(true, true));
    drop(queue);
    assert!(frames.recv().is_ok());
    assert!(frames.recv().is_err());
    assert_eq!(frames.try_recv(), Err(TryRecvError::Disconnected));
}
