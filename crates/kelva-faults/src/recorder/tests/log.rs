//! The lines of the log for the events.

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use tracing::Dispatch;
use tracing::subscriber::{DefaultGuard, NoSubscriber, set_default};

use super::*;

/// What this thread logs until the guards are dropped. The worker of these tests runs on the thread of its test.
#[derive(Clone, Default)]
pub(super) struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    /// The second guard is a log that takes nothing. With only one log in the process, a line that another thread is
    /// the first to write, without a log of its own, counts as unwanted by every thread from then on. With two of
    /// them each thread is asked.
    pub(super) fn new() -> (Self, (DefaultGuard, Dispatch)) {
        let log = Self::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(move || writer.clone())
            .finish();
        let second = Dispatch::new(NoSubscriber::new());
        (log, (set_default(subscriber), second))
    }

    pub(super) fn lines(&self) -> Vec<String> {
        let text = String::from_utf8(self.0.lock().unwrap().clone()).unwrap();
        text.lines().map(|line| line.trim().to_owned()).collect()
    }
}

/// The line of an event as it is in the file.
fn line(stored: &StoredEvent) -> String {
    let answer = match stored.event.answer {
        Answer::Fault => "fault",
        Answer::Clear => "clear",
        Answer::NotEvaluated(_) => "not_evaluated",
    };
    let (number, equipment) = (stored.sequence, equipment(1));
    format!(
        "INFO a fault event is stored event={number} rule=\"AHU-0039\" equipment={equipment} answer=\"{answer}\""
    )
}

#[test]
fn each_event_has_one_line_with_its_number_and_an_answer_that_stays_has_none() {
    let (log, _guard) = Log::new();
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let frames = fan.trip_and_clear();
    let count = frames.len();
    deliver(&mut queue, frames);
    catch_up(&mut worker);
    // The fan stays on and proves it, for an hour.
    deliver(&mut queue, fan.frames(720, true, true));
    catch_up(&mut worker);

    let events = stored(&folder);
    let lines: Vec<_> = events.iter().map(line).collect();
    assert_eq!(log.lines(), lines);
    assert!(events.len() < count, "{lines:#?}");
    for answer in ["fault", "clear", "not_evaluated"] {
        let says = format!(" answer=\"{answer}\"");
        assert!(lines.iter().any(|line| line.ends_with(&says)), "{answer}");
    }
}

/// A line says that the event is stored, so it waits for the disk, and there is one however often that is tried.
#[test]
fn an_event_that_waits_for_the_disk_has_its_line_when_it_is_stored_and_only_one() {
    let (log, _guard) = Log::new();
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = recorder(&folder);
    fill_the_disk(&folder, &mut recorder);
    let mut waits = 0;
    // The last pages of the tables still have room for some.
    while waits < 3 {
        let frame = each_an_event(&mut fan, 1).pop().unwrap();
        let change = recorder.held().changes.take(frame).unwrap();
        recorder.held().keep(change);
        waits += usize::from(recorder.store_next() == Some(Err(StoreError::Full)));
    }
    let before: Vec<_> = stored(&folder).iter().map(line).collect();
    assert_eq!(log.lines(), before);

    other(&folder).execute_batch("DROP TABLE filler").unwrap();
    // One came to the disk after all, and nobody was told.
    recorder.held().waiting[0].may_be_stored = true;
    let there = change_of_the_oldest(&recorder);
    let there = recorder.writer.at_the_store(|store| store.change(&there));
    let number = before.len() as u64 + 1;
    assert_eq!(there, Ok(Done::Stored(Some(number))));
    while recorder.store_next() == Some(Ok(())) {}
    let all: Vec<_> = stored(&folder).iter().map(line).collect();
    assert_eq!(all.len(), before.len() + 3);
    assert_eq!(log.lines(), all);
}
