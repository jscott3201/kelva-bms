//! A connection that is given up when its client takes nothing.

use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep, sleep_until};

/// What a connection and the stream on it tell each other.
#[derive(Clone, Debug, Default)]
pub(crate) struct Line(Arc<Mutex<State>>);

#[derive(Debug, Default)]
struct State {
    stuck_since: Option<Instant>,
    is_stream: bool,
}

impl Line {
    /// How long the client has taken nothing although something waits for it.
    ///
    /// Much of what is sent waits in buffers on its way, so a stream can go on for a long time without a sign
    /// of that.
    #[expect(
        clippy::disallowed_methods,
        reason = "how long a write to a client has waited, on Tokio's clock"
    )]
    pub(crate) fn stuck_for(&self) -> Duration {
        let since = self.lock().stuck_since;
        since.map_or(Duration::ZERO, |since| since.elapsed())
    }

    /// Whether a stream runs on the connection. It may last as long as one does.
    pub(crate) fn carries_a_stream(&self, is_stream: bool) {
        self.lock().is_stream = is_stream;
    }

    pub(super) fn is_stream(&self) -> bool {
        self.lock().is_stream
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing under the lock can panic halfway.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Fails a write that has waited for the client for too long without a byte gone. Without it a client that asks
/// and never reads holds its connection, and the answer in memory, for good.
#[derive(Debug)]
pub(super) struct Patient<Io> {
    io: Io,
    longest: Duration,
    /// Runs while the client takes nothing.
    stuck: Option<Pin<Box<Sleep>>>,
    line: Line,
}

impl<Io> Patient<Io> {
    pub(super) const fn new(io: Io, longest: Duration, line: Line) -> Self {
        Self {
            io,
            longest,
            stuck: None,
            line,
        }
    }

    /// What to say after `written`, which is how the write went.
    fn wait<T>(
        &mut self,
        written: Poll<io::Result<T>>,
        context: &mut Context<'_>,
    ) -> Poll<io::Result<T>> {
        if written.is_ready() {
            if self.stuck.take().is_some() {
                self.line.lock().stuck_since = None;
            }
            return written;
        }
        let stuck = self.stuck.get_or_insert_with(|| {
            #[expect(
                clippy::disallowed_methods,
                reason = "the limit of a write to a client, on Tokio's clock"
            )]
            let now = Instant::now();
            self.line.lock().stuck_since = Some(now);
            Box::pin(sleep_until(now + self.longest))
        });
        ready!(stuck.as_mut().poll(context));
        Poll::Ready(Err(io::ErrorKind::TimedOut.into()))
    }
}

impl<Io: AsyncRead + Unpin> AsyncRead for Patient<Io> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(context, buffer)
    }
}

impl<Io: AsyncWrite + Unpin> AsyncWrite for Patient<Io> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.io).poll_write(context, bytes);
        self.wait(written, context)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let flushed = Pin::new(&mut self.io).poll_flush(context);
        self.wait(flushed, context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        let shut = Pin::new(&mut self.io).poll_shutdown(context);
        self.wait(shut, context)
    }
}
