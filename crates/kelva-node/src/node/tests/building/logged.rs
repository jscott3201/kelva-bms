//! What a node logs, for the test that runs it on its own thread.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tracing::subscriber::DefaultGuard;

/// What the node logs on this thread, from when this is made until it is dropped.
pub struct Log {
    lines: Lines,
    _guard: DefaultGuard,
}

#[derive(Clone, Default)]
pub struct Lines(Arc<Mutex<Vec<u8>>>);

impl Lines {
    pub fn lock(&self) -> MutexGuard<'_, Vec<u8>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    pub fn new() -> Self {
        let lines = Lines::default();
        let writer = lines.clone();
        let log = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(move || writer.clone());
        Self {
            lines,
            _guard: tracing::subscriber::set_default(log.finish()),
        }
    }

    /// The lines so far that have `words` in them.
    pub fn with(&self, words: &str) -> Vec<String> {
        let all = String::from_utf8(self.lines.lock().clone()).unwrap();
        let lines = all.lines().filter(|line| line.contains(words));
        lines.map(|line| line.trim().to_owned()).collect()
    }
}

/// Calls `act` with each line that the node logs on this thread, at the moment when it does, until what this gives is
/// dropped.
pub fn on_each_line(act: impl Fn(&str) + Send + Sync + 'static) -> DefaultGuard {
    struct Line<F>(Arc<F>);

    impl<F: Fn(&str)> io::Write for Line<F> {
        fn write(&mut self, line: &[u8]) -> io::Result<usize> {
            (self.0)(&String::from_utf8_lossy(line));
            Ok(line.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let act = Arc::new(act);
    let log = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || Line(Arc::clone(&act)));
    tracing::subscriber::set_default(log.finish())
}
