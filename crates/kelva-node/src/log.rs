//! The log: one line for each event, on stderr.
//!
//! A thread of its own writes the lines. Whoever reads them can stop reading, such as a terminal that is paused or a
//! service manager that hangs, and a write to it then waits for good. The stop of the node waits for nobody, so it
//! can release what the node holds. Lines that find no room are lost, and the log says how many.
//!
//! Only the node's own crates are in it. What the protocol stacks log is about single messages, and anybody on the
//! network can send those.

use std::io::{self, Write};
use std::panic;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use tracing::error;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::prelude::*;

/// How many lines wait at most.
const LINES: usize = 1024;

enum Entry {
    Line(Vec<u8>),
    /// Tells this one when every line before is written.
    Written(Sender<()>),
}

/// The log. A copy writes to the same one.
#[derive(Clone, Debug)]
pub struct Log {
    entries: SyncSender<Entry>,
    lost: Arc<AtomicU64>,
}

impl Log {
    /// Starts the log of this process on stderr, and puts every panic into it.
    ///
    /// # Errors
    ///
    /// When there is no thread for it, or the process has a log already.
    pub fn start() -> io::Result<Self> {
        let log = Self::to(io::stderr(), LINES)?;
        let lines = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_target(false)
            // It would write to stderr itself, and wait.
            .log_internal_errors(false)
            .with_writer(log.clone());
        let own = Targets::new().with_target("kelva", LevelFilter::INFO);
        let log_of_all = tracing_subscriber::registry().with(lines).with(own);
        log_of_all.try_init().map_err(io::Error::other)?;
        panic::set_hook(Box::new(|panic| {
            let thread = thread::current();
            let place = panic.location().map(ToString::to_string);
            let cause = panic.payload_as_str().unwrap_or("unknown");
            error!(thread = thread.name(), place, cause, "a panic");
        }));
        Ok(log)
    }

    fn to(mut out: impl Write + Send + 'static, lines: usize) -> io::Result<Self> {
        let (entries, receiver) = sync_channel(lines);
        let lost = Arc::new(AtomicU64::new(0));
        let log = Self {
            entries,
            lost: Arc::clone(&lost),
        };
        let write = move || write(&receiver, &lost, &mut out);
        thread::Builder::new()
            .name("kelva-log".to_owned())
            .spawn(write)?;
        Ok(log)
    }

    /// Waits until every line so far is written, for `limit` at most.
    pub fn finish(&self, limit: Duration) {
        #[expect(
            clippy::disallowed_methods,
            reason = "the limit of the last wait of the process, in a thread that blocks"
        )]
        let now = Instant::now;
        let end = now() + limit;
        let (tell, told) = channel();
        let mut entry = Entry::Written(tell);
        while let Err(TrySendError::Full(back)) = self.entries.try_send(entry) {
            if now() >= end {
                return;
            }
            entry = back;
            thread::sleep(Duration::from_millis(5));
        }
        let _ = told.recv_timeout(end.saturating_duration_since(now()));
    }
}

fn write(entries: &Receiver<Entry>, lost: &AtomicU64, out: &mut impl Write) {
    for entry in entries {
        // Without anybody who reads there is nobody to tell of an error either.
        match entry {
            Entry::Line(line) => {
                let _ = out.write_all(&line);
            }
            Entry::Written(tell) => {
                let _ = tell.send(());
            }
        }
        let lost = lost.swap(0, Ordering::Relaxed);
        if lost > 0 {
            let _ = writeln!(
                out,
                "{lost} lines of the log are lost here, because nobody read them"
            );
        }
    }
}

impl<'a> MakeWriter<'a> for Log {
    type Writer = &'a Self;

    fn make_writer(&'a self) -> Self::Writer {
        self
    }
}

/// It gets a whole line at a time, and never waits.
impl Write for &Log {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        if self.entries.try_send(Entry::Line(line.to_owned())).is_err() {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]
mod tests {
    use std::sync::mpsc::RecvTimeoutError;

    use super::*;

    /// Gives every write to the test, and waits until the test has taken it.
    struct Slow(SyncSender<String>);

    impl Write for Slow {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let text = String::from_utf8(bytes.to_owned()).unwrap();
            self.0.send(text).map_err(io::Error::other)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn nobody_waits_for_a_log_that_nobody_reads_and_it_says_what_is_lost() {
        let (writes, written) = sync_channel(0);
        let log = Log::to(Slow(writes), 3).unwrap();
        writeln!(&log, "first").unwrap();
        // It is in the hands of the thread, or still in the line: three or four more find room.
        for number in 0..100 {
            (&log)
                .write_all(format!("line {number}\n").as_bytes())
                .unwrap();
        }
        let began = Instant::now();
        log.finish(Duration::from_millis(50));
        assert!(began.elapsed() < Duration::from_secs(10));

        let next = || written.recv_timeout(Duration::from_secs(10));
        assert_eq!(next().as_deref(), Ok("first\n"));
        let (mut lines, mut lost) = (0, 0);
        while lines + lost < 100 {
            let text = next().unwrap();
            if text.starts_with("line ") {
                lines += 1;
            } else if let Ok(count) = text.parse::<u64>() {
                lost += count;
            }
        }
        assert!((2..=4).contains(&lines), "{lines}");
    }

    #[test]
    fn every_line_is_written_when_the_log_is_finished() {
        let (writes, written) = sync_channel(100);
        let log = Log::to(Slow(writes), 100).unwrap();
        for number in 0..50 {
            (&log).write_all(format!("{number}\n").as_bytes()).unwrap();
        }
        log.finish(Duration::from_secs(10));
        assert_eq!(written.try_iter().count(), 50);
        drop(log);
        let ended = written.recv_timeout(Duration::from_secs(10));
        assert_eq!(ended, Err(RecvTimeoutError::Disconnected));
    }
}
