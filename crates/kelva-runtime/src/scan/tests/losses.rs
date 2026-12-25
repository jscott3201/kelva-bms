//! A loss that is told while threads run many instances.

use super::*;
use crate::frame::RunStart;
use crate::loader::OrderBook;
use crate::tests::made_up_rule::point;

/// The shortest time after which a sample is from after a loss.
const A_MOMENT: Duration = Duration::from_millis(1);

/// An instance that starts now and hears of the losses of `table`.
pub fn told_instance(table: &Table) -> Instance {
    let book = OrderBook::default();
    let instance = Instance::start_due_told(&book, &table.losses, table.bound(), table.now());
    book.work_off();
    instance
}

/// Adds such an instance, and gives its frames too.
pub fn add_told(pool: &mut ScanPool, table: &Table, number: u8) -> (InstanceHandle, FrameReceiver) {
    let (queue, frames) = frame_queue(some(16));
    let handle = pool.add(equipment(number), told_instance(table), queue);
    (handle.unwrap(), frames)
}

/// The number of the run, the place of the frame in it, and why it began.
fn next(frames: &FrameReceiver) -> (u64, u64, RunStart) {
    let frame = frames.recv_timeout(PATIENCE).unwrap();
    (frame.run.number, frame.number, frame.run.cause)
}

/// Gives each frame on, and holds its thread up in the first one until the test lets go of it.
struct HoldsTheFirst {
    frames: FrameQueue,
    until: Receiver<()>,
}

impl FrameSink for HoldsTheFirst {
    fn deliver(&mut self, frame: Frame) {
        self.frames.deliver(frame);
        // It ends with an error at once when the test has let go.
        let _ = self.until.recv();
    }
}

#[test]
fn a_step_that_is_told_in_the_middle_of_a_frame_waits_for_nobody_and_reaches_every_instance_once() {
    let table = table();
    let mut pool = threads(2, &table);
    let others: Vec<_> = (0..40).map(|it| add_told(&mut pool, &table, it)).collect();
    for (_, frames) in &others {
        assert_eq!(next(frames), (1, 0, RunStart::Load));
    }
    let (let_go, until) = channel();
    let (queue, frames) = frame_queue(some(16));
    let sink = HoldsTheFirst {
        frames: queue,
        until,
    };
    let held = pool.add(equipment(40), told_instance(&table), sink);
    let held = held.unwrap().thread();
    assert_eq!(next(&frames), (1, 0, RunStart::Load));
    let (beside_it, elsewhere): (Vec<_>, Vec<_>) = others
        .iter()
        .partition(|(handle, _)| handle.thread() == held);
    assert_eq!((beside_it.len(), elsewhere.len()), (20, 20));

    // It is back although the frame of the held one still runs.
    table.lose_an_hour();
    table.clock.advance(A_MOMENT);
    table.take(HIGH, None);
    table.clock.advance(PERIOD - A_MOMENT);
    answer(&pool, &[1 - held]);
    for (_, frames) in &elsewhere {
        assert_eq!(next(frames), (2, 0, RunStart::ClockStep));
    }
    for (_, frames) in &beside_it {
        assert_eq!(frames.try_recv(), Err(TryRecvError::Empty));
    }
    drop(let_go);
    let all = others.iter().map(|(_, frames)| frames).chain([&frames]);
    let all: Vec<_> = all.collect();
    for (_, frames) in &beside_it {
        assert_eq!(next(frames), (2, 0, RunStart::ClockStep));
    }
    assert_eq!(next(&frames), (2, 0, RunStart::ClockStep));
    for number in 1..4 {
        pass(&pool, &table, &[0, 1]);
        for frames in &all {
            assert_eq!(next(frames), (2, number, RunStart::ClockStep));
        }
    }
    assert_eq!(pool.stop(), Ok(()));
}

#[test]
fn a_step_back_and_a_lapse_of_a_point_that_nobody_reads_reach_no_instance() {
    let table = table();
    let mut pool = threads(2, &table);
    let added: Vec<_> = (0..20).map(|it| add_told(&mut pool, &table, it)).collect();
    for number in 0..4 {
        for (_, frames) in &added {
            assert_eq!(next(frames), (1, number, RunStart::Load));
        }
        let before = table.now();
        table
            .clock
            .set_civil(before.civil() - Duration::from_secs(3600));
        table.losses.clock_stepped(before, table.now());
        table
            .losses
            .lapsed([crate::tests::made_up_rule::other_point()]);
        pass(&pool, &table, &[0, 1]);
    }
    assert_eq!(pool.stop(), Ok(()));
}

#[test]
fn an_instance_that_was_between_two_threads_hears_what_was_told_meanwhile() {
    // Whether the loss is told before the instance is back, or when it is.
    for is_back in [false, true] {
        let table = table();
        let mut pool = threads(2, &table);
        let (handle, frames) = add_told(&mut pool, &table, 1);
        assert_eq!(next(&frames), (1, 0, RunStart::Load));
        let returning = handle.take_back().unwrap();
        if !is_back {
            table.losses.lapsed([point()]);
        }
        let instance = returning.wait().unwrap();
        if is_back {
            table.losses.lapsed([point()]);
        }
        let (queue, frames) = frame_queue(some(16));
        pool.add(equipment(2), instance, queue).unwrap();
        // The thread is awake, and may run the frame as soon as it is due. So the reading is there before that.
        table.clock.advance(A_MOMENT);
        table.take(HIGH, None);
        table.clock.advance(PERIOD - A_MOMENT);
        answer(&pool, &[0, 1]);
        assert_eq!(next(&frames), (2, 0, RunStart::InputGap));
        pass(&pool, &table, &[0, 1]);
        assert_eq!(next(&frames), (2, 1, RunStart::InputGap));
        assert_eq!(pool.stop(), Ok(()));
    }
}

/// Whoever tells of losses outlives the threads, and keeps nothing of them.
#[test]
fn a_loss_that_is_told_after_the_threads_have_stopped_does_nothing() {
    let table = table();
    let mut pool = threads(1, &table);
    let (_, frames) = add_told(&mut pool, &table, 1);
    assert_eq!(next(&frames), (1, 0, RunStart::Load));
    assert_eq!(pool.stop(), Ok(()));
    table.lose_an_hour();
    table.losses.lapsed([point()]);
    assert_eq!(frames.try_recv(), Err(TryRecvError::Disconnected));
}
