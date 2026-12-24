//! A request that never comes to an await again keeps a worker of the runtime.

use std::io;
use std::mem::forget;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::{Builder, Runtime};
use tokio::select;
use tokio::time::{sleep, timeout};
use tracing::dispatcher::{Dispatch, set_default};

use super::serving::Node;
use super::support::*;
use crate::limits::Limits;
use crate::serve::patient::Line;

const SECOND: Duration = Duration::from_secs(1);

/// The log of every worker of a runtime.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<u8>>>);

impl io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Lines {
    /// A runtime with two workers, whose lines are here.
    fn runtime(&self) -> Runtime {
        let writer = self.clone();
        let log = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(move || writer.clone());
        let log = Dispatch::new(log.finish());
        let mut runtime = Builder::new_multi_thread();
        // It is the one of the thread until that ends.
        runtime.on_thread_start(move || forget(set_default(&log)));
        runtime.worker_threads(2).enable_all().build().unwrap()
    }

    fn all(&self) -> Vec<String> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let all = String::from_utf8(all.clone()).unwrap();
        all.lines().map(|line| line.trim().to_owned()).collect()
    }

    /// Waits until there are so many. `runtime` is woken meanwhile, as the supervisor of the node does it.
    fn until(&self, count: usize, runtime: &Runtime) {
        let began = Instant::now();
        while self.all().len() < count {
            assert!(began.elapsed() < 30 * SECOND, "{:?}", self.all());
            runtime.spawn(async {});
            thread::sleep(SECOND / 1000);
        }
    }
}

/// A stream lasts longer than any request may, and has no line for that.
#[test]
fn a_request_that_blocks_its_worker_is_told_with_its_operation_and_the_api_goes_on_beside_it() {
    let lines = Lines::default();
    let runtime = lines.runtime();
    let site = Site::new();
    let limits = Limits {
        request_time: SECOND / 2,
        late_time: SECOND / 10,
        ..Limits::default()
    };
    let mut node = runtime.block_on(Node::start_with(&site, limits));
    let _stream = runtime.block_on(node.follow());
    let held = BLOCKS.lock().unwrap();
    let address = node.address;
    let began = Instant::now();
    let asked = runtime.spawn(async move {
        let mut connection = TcpStream::connect(address).await.unwrap();
        let request = format!("GET /api/v0/tests/block HTTP/1.1\r\nHost: {address}\r\n\r\n");
        connection.write_all(request.as_bytes()).await.unwrap();
        let _ = connection.read_to_end(&mut Vec::new()).await;
    });
    lines.until(1, &runtime);
    // Until its deadline it is nobody's business.
    assert!(began.elapsed() >= limits.request_time + limits.late_time);
    let told =
        "ERROR a request keeps a worker of the runtime past its deadline operation=\"tests.block\"";
    assert_eq!(runtime.block_on(node.get("/api/v0/points")).status, 200);
    // Whoever supervises it sees that it is well.
    assert_eq!(node.pulse.look(SECOND), Duration::ZERO);
    assert!(!asked.is_finished());
    assert_eq!(lines.all(), [told]);

    drop(held);
    runtime.block_on(asked).unwrap();
    lines.until(2, &runtime);
    let over = "INFO a request that kept a worker of the runtime has ended, and the worker is free again \
                operation=\"tests.block\"";
    assert_eq!(lines.all(), [told, over]);
    runtime.block_on(node.stop());
}

/// A connection goes on for as long as it likes when each worker lets go of it.
#[tokio::test(start_paused = true)]
async fn a_worker_is_kept_only_by_what_it_is_at_for_the_whole_time() {
    let line = Line::default();
    let limit = 5 * SECOND;
    let comes_and_goes = async {
        // Somebody is at it whenever anybody looks.
        line.turns();
        loop {
            sleep(limit - SECOND / 1000).await;
            line.turns();
            line.turns();
        }
    };
    select! {
        () = line.is_kept_for(limit) => panic!("each of them lets go of it"),
        () = comes_and_goes => {}
        () = sleep(3600 * SECOND) => {}
    }
    line.turns();
    let nobody = timeout(3600 * SECOND, line.is_kept_for(limit)).await;
    nobody.unwrap_err();
    line.turns();
    timeout(limit, line.is_kept_for(limit)).await.unwrap();
}
