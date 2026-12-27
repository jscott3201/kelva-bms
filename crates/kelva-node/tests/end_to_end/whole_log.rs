//! What the nodes in this process have logged, on whatever thread. A process has one such log, so a test that wants it needs
//! a process of its own, as nextest gives it.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Every line of this process from the moment on when [`begin`](Self::begin) was called.
#[derive(Clone, Default)]
pub struct WholeLog(Arc<Mutex<Vec<u8>>>);

impl io::Write for WholeLog {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl WholeLog {
    /// Begins to write down what is logged.
    pub fn begin() -> Self {
        let log = Self::default();
        let writer = log.clone();
        let lines = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(move || writer.clone());
        let is_the_only_one = tracing::subscriber::set_global_default(lines.finish());
        is_the_only_one.expect("run each test in a process of its own, as nextest does");
        log
    }

    fn lock(&self) -> MutexGuard<'_, Vec<u8>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The lines so far that have `words` in them.
    pub fn with(&self, words: &str) -> Vec<String> {
        let all = String::from_utf8(self.lock().clone()).unwrap();
        let lines = all.lines().filter(|line| line.contains(words));
        lines.map(|line| line.trim().to_owned()).collect()
    }

    /// The one line that has `words` in it.
    pub fn one_with(&self, words: &str) -> String {
        let mut lines = self.with(words);
        assert_eq!(lines.len(), 1, "{words}: {lines:#?}");
        lines.remove(0)
    }
}
