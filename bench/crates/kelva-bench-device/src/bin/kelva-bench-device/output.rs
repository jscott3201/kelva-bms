//! What the program prints, written by a thread of its own for each stream.
//!
//! Whoever reads the output can stop reading: a terminal paused with Ctrl+S, or a pipe into a
//! program that hangs. A write to it then waits until they read again. The device must not wait
//! with it, and neither must its stop, so printing never waits. A message that finds no room is
//! lost, and the stream says how many were lost once it moves again. A stream that cannot be
//! written at all, such as a closed pipe, is said once on standard error.

use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread;
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout_at};

/// How many messages wait at most on each stream. A message is one piece of text, such as a line
/// or the table of points.
const MESSAGES: usize = 256;

/// What begins each line on standard error.
const NAME: &str = "kelva-bench-device: ";

/// What follows the count of lost messages, on the stream that lost them.
const LOST: &str = " messages of this program are lost here, because nobody read them.\n";

/// The program's standard output and standard error. A clone prints to the same ones.
#[derive(Clone)]
pub struct Printer {
    output: Stream,
    errors: Stream,
}

impl Printer {
    /// Starts a thread for each stream.
    ///
    /// # Errors
    ///
    /// When there is no thread for one.
    pub fn start() -> io::Result<Self> {
        let errors = Stream::start("standard error", io::stderr(), MESSAGES, None)?;
        let failed = Failed {
            errors: errors.clone(),
            stream: "standard output",
        };
        let output = Stream::start("standard output", io::stdout(), MESSAGES, Some(failed))?;
        Ok(Self { output, errors })
    }

    /// Prints `text` on standard output, as it is.
    pub fn say(&self, text: &str) {
        self.output.send(text.to_owned());
    }

    /// Prints `text` on standard error, for a refusal or a failure, after the program's name and
    /// with a line feed.
    pub fn complain(&self, text: &str) {
        self.errors.send(format!("{NAME}{text}\n"));
    }

    /// Waits until every message so far is written on both streams, until `deadline` at most.
    pub async fn finish(&self, deadline: Instant) {
        self.output.finish(deadline).await;
        self.errors.finish(deadline).await;
    }

    /// Waits until every message so far is written on standard error, until `deadline` at most.
    pub async fn finish_complaints(&self, deadline: Instant) {
        self.errors.finish(deadline).await;
    }
}

enum Entry {
    Text(String),
    /// Tells this one when every message before it is written.
    Written(oneshot::Sender<()>),
}

/// Where a stream that cannot be written says so.
struct Failed {
    errors: Stream,
    /// The stream's name, as a person knows it.
    stream: &'static str,
}

/// One stream, and its thread.
#[derive(Clone)]
struct Stream {
    entries: SyncSender<Entry>,
    lost: Arc<AtomicU64>,
}

impl Stream {
    fn start(
        name: &str,
        mut out: impl Write + Send + 'static,
        room: usize,
        failed: Option<Failed>,
    ) -> io::Result<Self> {
        let (entries, receiver) = sync_channel(room);
        let lost = Arc::new(AtomicU64::new(0));
        let stream = Self {
            entries,
            lost: Arc::clone(&lost),
        };
        let write = move || write(&receiver, &lost, &mut out, failed.as_ref());
        thread::Builder::new().name(name.to_owned()).spawn(write)?;
        Ok(stream)
    }

    /// Never waits: a message that finds no room is counted as lost.
    fn send(&self, text: String) {
        if self.entries.try_send(Entry::Text(text)).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }

    async fn finish(&self, deadline: Instant) {
        let (tell, told) = oneshot::channel();
        let mut entry = Entry::Written(tell);
        loop {
            match self.entries.try_send(entry) {
                Ok(()) => break,
                Err(TrySendError::Full(back)) if Instant::now() < deadline => {
                    entry = back;
                    sleep(Duration::from_millis(5)).await;
                }
                Err(_) => return,
            }
        }
        let _ = timeout_at(deadline, told).await;
    }
}

fn write(
    entries: &Receiver<Entry>,
    lost: &AtomicU64,
    out: &mut impl Write,
    failed: Option<&Failed>,
) {
    let mut said_so = false;
    for entry in entries {
        let written = match entry {
            Entry::Text(text) => out.write_all(text.as_bytes()).and_then(|()| out.flush()),
            Entry::Written(tell) => {
                let _ = tell.send(());
                Ok(())
            }
        };
        let lost = lost.swap(0, Ordering::Relaxed);
        let told = if lost > 0 {
            // One write, as a message is.
            let note = format!("{lost}{LOST}");
            out.write_all(note.as_bytes()).and_then(|()| out.flush())
        } else {
            Ok(())
        };
        if let (Err(error), Some(failed), false) = (written.and(told), failed, said_so) {
            said_so = true;
            let stream = failed.stream;
            failed.errors.send(format!(
                "{NAME}{stream} cannot be written, so what the program says there is lost: {error}\n"
            ));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]
mod tests {
    use std::sync::mpsc::{Receiver, SyncSender};
    use std::time::Duration;

    use tokio::time::Instant;

    use super::*;

    /// A reader that takes one write each time the test asks.
    struct Slow(SyncSender<String>);

    impl Write for Slow {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let text = String::from_utf8_lossy(bytes).into_owned();
            self.0.send(text).map_err(io::Error::other)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// A pipe whose reader has gone.
    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(10)
    }

    /// Every message the slow reader gets, until it has seen `messages` of them, lost ones
    /// included. Returns the written ones and the count of lost ones.
    fn take(written: &Receiver<String>, messages: u64) -> (Vec<String>, u64) {
        let (mut taken, mut lost) = (Vec::new(), 0);
        while taken.len() as u64 + lost < messages {
            let text = written.recv_timeout(Duration::from_secs(10)).unwrap();
            match text.strip_suffix(LOST) {
                Some(count) => lost += count.parse::<u64>().unwrap(),
                None => taken.push(text),
            }
        }
        (taken, lost)
    }

    #[test]
    fn nobody_waits_for_an_output_that_nobody_reads_and_it_says_what_is_lost() {
        let (writes, written) = sync_channel(0);
        let stream = Stream::start("test output", Slow(writes), 4, None).unwrap();
        let begun = std::time::Instant::now();
        for message in 0..100 {
            stream.send(format!("{message}\n"));
        }
        assert!(begun.elapsed() < Duration::from_secs(1), "a message waited");

        let (taken, lost) = take(&written, 100);
        // The thread has one in hand, and the queue holds four; the rest find no room.
        assert!(lost >= 90, "only {lost} lost");
        assert_eq!(taken[0], "0\n", "the first message is written");
        let numbers: Vec<u64> = taken
            .iter()
            .map(|text| text.trim().parse().unwrap())
            .collect();
        assert!(numbers.is_sorted(), "{numbers:?}");
    }

    #[tokio::test]
    async fn every_message_is_written_in_order_when_the_output_is_finished() {
        let (writes, written) = sync_channel(1000);
        let stream = Stream::start("test output", Slow(writes), 100, None).unwrap();
        for message in 0..50 {
            stream.send(format!("{message}\n"));
        }
        stream.finish(soon()).await;
        let taken: Vec<String> = written.try_iter().collect();
        let expected: Vec<String> = (0..50).map(|message| format!("{message}\n")).collect();
        assert_eq!(taken, expected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_finish_gives_up_at_its_deadline_on_an_output_that_nobody_reads() {
        let (writes, _written) = sync_channel(0);
        let stream = Stream::start("test output", Slow(writes), 2, None).unwrap();
        for message in 0..10 {
            stream.send(format!("{message}\n"));
        }
        let deadline = Instant::now() + Duration::from_millis(50);
        stream.finish(deadline).await;
        assert!(Instant::now() < deadline + Duration::from_secs(1));
    }

    #[tokio::test]
    async fn an_output_that_cannot_be_written_is_said_once_on_standard_error() {
        let (complaints, complained) = sync_channel(100);
        let errors = Stream::start("test errors", Slow(complaints), 100, None).unwrap();
        let failed = Failed {
            errors: errors.clone(),
            stream: "standard output",
        };
        let output = Stream::start("test output", Closed, 100, Some(failed)).unwrap();
        for message in 0..5 {
            output.send(format!("{message}\n"));
        }
        output.finish(soon()).await;
        errors.finish(soon()).await;
        let said: Vec<String> = complained.try_iter().collect();
        let [complaint] = said.as_slice() else {
            panic!("one complaint, not {said:?}");
        };
        assert!(
            complaint.starts_with(
                "kelva-bench-device: standard output cannot be written, so what the program says \
                 there is lost: "
            ),
            "{complaint}"
        );
        assert!(complaint.ends_with('\n'), "{complaint}");
    }
}
