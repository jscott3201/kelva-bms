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
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use kelva_base::meter::{Found, Written};
use kelva_base::supervision::Thread;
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
    /// How many lines find a place in it.
    places: usize,
    /// The bytes of the lines that are not written yet, also of the one that is being written.
    waiting: Arc<AtomicUsize>,
    lost: Arc<AtomicU64>,
    written: Written,
}

/// Counts what `out` takes. What a disk gets of it, and when, is up to whoever reads the log.
struct Counting<W> {
    out: W,
    written: Written,
}

impl<W: Write> Write for Counting<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let taken = self.out.write(bytes)?;
        self.written.add(taken as u64);
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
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

    fn to(out: impl Write + Send + 'static, lines: usize) -> io::Result<Self> {
        let (entries, receiver) = sync_channel(lines);
        let (lost, waiting) = (Arc::new(AtomicU64::new(0)), Arc::default());
        let log = Self {
            entries,
            places: lines,
            waiting: Arc::clone(&waiting),
            lost: Arc::clone(&lost),
            written: Written::of(Found::Counted),
        };
        let written = log.written();
        let mut out = Counting { out, written };
        let write = move || write(&receiver, &waiting, &lost, &mut out);
        Thread::spawn("kelva-log", write)?;
        Ok(log)
    }

    /// How many bytes of lines have gone out. A line that is lost is none of them.
    pub fn written(&self) -> Written {
        self.written.clone()
    }

    /// About how many bytes of memory the lines take that wait to be written, with their places. The places are there from
    /// the start.
    pub fn memory(&self) -> u64 {
        let places = self.places * size_of::<Entry>();
        let bytes = places + self.waiting.load(Ordering::Relaxed);
        bytes.try_into().unwrap_or(u64::MAX)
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

fn write(entries: &Receiver<Entry>, waiting: &AtomicUsize, lost: &AtomicU64, out: &mut impl Write) {
    for entry in entries {
        // Without anybody who reads there is nobody to tell of an error either.
        match entry {
            Entry::Line(line) => {
                let _ = out.write_all(&line);
                waiting.fetch_sub(line.len(), Ordering::Relaxed);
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
        // Before it is sent: the thread of the log may have written it by the time that this goes on.
        self.waiting.fetch_add(line.len(), Ordering::Relaxed);
        if self.entries.try_send(Entry::Line(line.to_owned())).is_err() {
            self.waiting.fetch_sub(line.len(), Ordering::Relaxed);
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
    use std::env;
    use std::error::Error;
    use std::fmt::{self, Debug, Display};
    use std::hint::black_box;
    use std::process::Command;
    use std::sync::mpsc::RecvTimeoutError;

    use kelva_base::meter::Reading;
    use kelva_base::redacted::{Personal, Secret};
    use kelva_base::supervision::dying::die_again;
    use tracing::info;

    use super::*;

    /// Tells the test below that it is the process that logs, and which value it is to wrap.
    const WRAPPED: &str = "KELVA_TEST_WRAPPED";

    /// An error that has the value it is about, as one of the node's own could.
    #[derive(Debug)]
    struct Refuses<T>(T);

    impl<T: Display> Display for Refuses<T> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "refuses {}", self.0)
        }
    }

    impl<T: Debug + Display> Error for Refuses<T> {}

    /// Every road into the log.
    fn log_in_every_form<T: Debug + Display + Send + Sync + 'static>(value: T) {
        info!(%value, debug = ?value, "a field");
        info!("a message {value} {value:?} {value:#?}");
        let held = Some(&value);
        info!(?held, "a type that holds it");
        let error = Refuses(value);
        info!(%error, debug = ?error, "an error");
        let error: Box<dyn Error + Send + Sync> = Box::new(error);
        info!(error = &*error as &dyn Error, "an error by its trait");
        let panics = thread::spawn(move || {
            let words = format!("{error} {error:?}");
            let _ = panic::catch_unwind(|| panic!("{words}"));
            black_box(Err::<(), _>(error)).unwrap();
        });
        assert!(panics.join().is_err());
    }

    /// In a process of its own, because the log and the hook for panics are those of the whole process.
    #[test]
    fn no_line_of_the_log_has_a_secret_or_a_personal_value_in_any_form() {
        if let Ok(value) = env::var(WRAPPED) {
            let log = Log::start().unwrap();
            info!(control = value, "it is not wrapped");
            log_in_every_form(Personal::new(value.clone()));
            log_in_every_form(Secret::new(value));
            log.finish(Duration::from_secs(10));
            return;
        }
        // Another one in each run, and nothing in the source looks like a password.
        let value = format!("value-{}-of-this-run", std::process::id());
        let name = "no_line_of_the_log_has_a_secret_or_a_personal_value_in_any_form";
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", &format!("log::tests::{name}"), "--nocapture"])
            .env(WRAPPED, &value)
            .output()
            .unwrap();
        let log = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{log}");
        // The panics are in the log through the hook, and nothing but the log writes to stderr.
        assert_eq!(log.matches(" a panic ").count(), 4, "{log}");
        for marker in ["[personal]", "[secret]"] {
            assert_eq!(log.matches(marker).count(), 12, "{log}");
        }
        let with_it: Vec<_> = log.lines().filter(|line| line.contains(&value)).collect();
        assert!(
            matches!(*with_it, [line] if line.contains("it is not wrapped")),
            "{log}"
        );
    }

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

    /// Takes ten bytes at a time, and none of a line that begins with `x`.
    struct Picky(SyncSender<usize>);

    impl Write for Picky {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes[0] == b'x' {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let taken = bytes.len().min(10);
            self.0.send(taken).map_err(io::Error::other)?;
            Ok(taken)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_log_counts_the_bytes_that_were_taken_and_none_of_a_line_that_was_lost_or_not_taken() {
        let (takes, taken) = sync_channel(1_000);
        let log = Log::to(Picky(takes), 100).unwrap();
        for line in ["a line of 26 bytes in all\n", "x is not taken\n", "short\n"] {
            (&log).write_all(line.as_bytes()).unwrap();
        }
        log.finish(Duration::from_secs(10));
        assert_eq!(taken.try_iter().sum::<usize>(), 26 + 6);
        assert_eq!(
            log.written().total(),
            Reading::Known(26 + 6, Found::Counted)
        );

        // Nobody reads: three or four lines find room, and the other ones are lost.
        let (writes, written) = sync_channel(0);
        let log = Log::to(Slow(writes), 3).unwrap();
        (0..100).for_each(|_| (&log).write_all(b"a line\n").unwrap());
        let counted = log.written();
        // Without its last copy the thread of the log ends once it has written what waits.
        drop(log);
        let bytes = written.iter().map(|text| text.len() as u64).sum();
        // The line about the lost ones counts too.
        assert!((7 * 2 + 1..7 * 100).contains(&bytes), "{bytes}");
        assert_eq!(counted.total(), Reading::Known(bytes, Found::Counted));
    }

    #[test]
    fn the_log_takes_its_places_and_the_lines_that_wait_and_none_that_was_written_or_lost() {
        let (writes, written) = sync_channel(0);
        let log = Log::to(Slow(writes), 3).unwrap();
        let empty = log.memory();
        assert_eq!(empty, 3 * size_of::<Entry>() as u64);
        // The thread has one in its hands that nobody takes from there, three find a place, and the other ones are lost.
        let end = Instant::now() + Duration::from_secs(10);
        while log.memory() != empty + 4 * 7 {
            assert!(Instant::now() < end, "{}", log.memory());
            (&log).write_all(b"seven b").unwrap();
        }
        (0..100).for_each(|_| (&log).write_all(b"seven b").unwrap());
        assert_eq!(log.memory(), empty + 4 * 7);
        let read = thread::spawn(move || written.iter().count());
        log.finish(Duration::from_secs(10));
        assert_eq!(log.memory(), empty);
        drop(log);
        assert!(read.join().unwrap() >= 4);
    }

    /// Dies at the first write.
    struct Dies(Sender<()>);

    impl Write for Dies {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            die_again(self.0.clone())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Nobody has the thread of the log, and nobody watches it. There is room for the later lines, if somebody took them.
    #[test]
    fn a_log_that_dies_of_what_panics_again_ends_no_process_and_loses_each_later_line() {
        let (tells, is_gone) = channel();
        let log = Log::to(Dies(tells), 3).unwrap();
        writeln!(&log, "it dies of this").unwrap();
        is_gone.recv_timeout(Duration::from_secs(30)).unwrap();
        for lost in 1..=2 {
            (&log).write_all(b"a later line\n").unwrap();
            assert_eq!(log.lost.load(Ordering::Relaxed), lost);
        }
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
