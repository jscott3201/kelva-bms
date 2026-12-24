//! Frames into a file, and the events out of it.

use std::num::NonZeroUsize;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use kelva_base::clock::Clock;
use kelva_base::id::EquipmentId;
use kelva_base::store::Store;
use kelva_base::supervision::Heartbeat;
use kelva_faults::event::{AnswerEvent, StoredEvent};
use kelva_faults::reader::EventReader;
use kelva_faults::recorder::{Recorder, Recording};
use kelva_runtime::frame::{Answer, Frame};
use kelva_runtime::sink::{FrameQueue, FrameSink, frame_queue};

use crate::fan::{Folder, ROOM, equipment, recorder_id, rule, stamps};

/// A recording that runs, and the end of its queue that the scan thread has in the node.
pub fn start(path: &Path, equipment: EquipmentId, clock: Clock) -> (FrameQueue, Recording) {
    let (queue, frames) = frame_queue(ROOM);
    let recorder = open(&Store::open(path).unwrap(), equipment, clock.clone());
    (
        queue,
        recorder.start(frames, clock, Heartbeat::default()).unwrap(),
    )
}

/// A recorder that takes the time of its events from `clock`.
pub fn open(store: &Store, equipment: EquipmentId, clock: Clock) -> Recorder {
    Recorder::open(store, &rule(), equipment, stamps(clock), recorder_id()).unwrap()
}

/// Records the frames in a session of their own, with an orderly stop.
pub fn record(path: &Path, frames: &[Frame], clock: Clock) {
    record_for(equipment(1), path, frames, clock);
}

pub fn record_for(equipment: EquipmentId, path: &Path, frames: &[Frame], clock: Clock) {
    let (mut queue, recording) = start(path, equipment, clock);
    for frame in frames {
        queue.deliver(frame.clone());
    }
    drop(queue);
    assert_eq!(recording.stop().unwrap().unstored, 0);
}

/// Every event in the file.
pub fn stored(path: &Path) -> Vec<StoredEvent> {
    let page = EventReader::open(path)
        .unwrap()
        .after(0, NonZeroUsize::MAX)
        .unwrap();
    let last = page.events.last().map_or(0, |stored| stored.sequence);
    assert_eq!(page.newest, last, "there is more than one page");
    page.events
}

/// What is stored of a session with these frames, in a file of its own.
pub fn events_of(frames: &[Frame], clock: Clock) -> Vec<AnswerEvent> {
    let folder = Folder::new();
    record(&folder.file(), frames, clock);
    let stored = stored(&folder.file()).into_iter();
    stored.map(|stored| stored.event).collect()
}

pub fn answers(events: &[AnswerEvent]) -> Vec<Answer> {
    events.iter().map(|event| event.answer.clone()).collect()
}

/// Long enough for another thread to do its work, however busy the machine is.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// Waits for what another thread is about to do.
pub fn wait_until(is_so: impl Fn() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(began.elapsed() < PATIENCE, "it did not happen");
        thread::sleep(Duration::from_millis(1));
    }
}
