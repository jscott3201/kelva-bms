//! The connections that are open.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::future::{pending, poll_fn};
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::body::Bytes;
use axum::http::Request;
use http_body_util::BodyExt;
use hyper::body::{Frame, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use kelva_base::supervision::Pass;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{oneshot, watch};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::sleep;
use tracing::{error, info};

use super::patient::{Line, Patient};
use crate::app::App;
use crate::footprint::{ApiFootprint, Taken};
use crate::http::Front;
use crate::limits::{Limits, MOST_HEAD_BYTES, MOST_HEAD_FIELDS};
use crate::problem::{PROBLEM_JSON, Problem};

/// Every connection, each with a task of its own. A connection carries one request and is closed after the
/// answer.
pub(crate) struct Connections {
    tasks: JoinSet<()>,
    front: Arc<Front>,
    footprint: ApiFootprint,
    silent: Silent,
    limits: Limits,
    pass: Pass,
    stopping: watch::Receiver<bool>,
    count: u64,
}

/// The connections that have sent no whole request yet, by their number. The first is the oldest.
///
/// When there is no room for a new connection, the oldest of these makes it. So a program that opens
/// connections and says nothing keeps nobody out.
///
/// A connection is here before its task begins, and what ends the task follows.
#[derive(Clone, Debug, Default)]
struct Silent(Arc<Mutex<BTreeMap<u64, Option<AbortHandle>>>>);

impl Silent {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<u64, Option<AbortHandle>>> {
        // Nothing under the lock can panic halfway.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Takes a connection out of the silent ones when it has spoken, and at its end.
struct UntilItSpeaks {
    silent: Silent,
    number: u64,
}

impl UntilItSpeaks {
    fn it_spoke(&self) {
        self.silent.lock().remove(&self.number);
    }
}

impl Drop for UntilItSpeaks {
    fn drop(&mut self) {
        self.it_spoke();
    }
}

impl Connections {
    pub(crate) fn new(front: Arc<Front>, app: &App) -> Self {
        Self {
            tasks: JoinSet::new(),
            front,
            footprint: app.footprint.clone(),
            silent: Silent::default(),
            limits: app.limits,
            pass: app.pass.clone(),
            stopping: app.stopping.clone(),
            count: 0,
        }
    }

    /// Serves one more connection. When there is no room, the oldest silent one is closed for it. When none is
    /// silent, this one is told so and closed.
    pub(crate) fn take(&mut self, stream: TcpStream) {
        if self.tasks.len() >= self.limits.connections {
            let oldest = self.silent.lock().pop_first();
            let Some((_, Some(oldest))) = oldest else {
                refuse(&stream, &Problem::too_many_connections(&self.limits));
                return;
            };
            oldest.abort();
        }
        // Messages of a stream are small, and go out at once.
        let _ = stream.set_nodelay(true);
        self.start(stream);
    }

    /// Serves one more connection, whether there is room or not.
    pub(crate) fn start(&mut self, io: impl AsyncRead + AsyncWrite + Unpin + Send + 'static) {
        self.count += 1;
        let number = self.count;
        let until_it_speaks = UntilItSpeaks {
            silent: self.silent.clone(),
            number,
        };
        let line = Line::default();
        let (ends, ended) = oneshot::channel();
        let serving = serve(
            io,
            Arc::clone(&self.front),
            Arc::new(self.footprint.connection()),
            until_it_speaks,
            line.clone(),
            self.limits,
            self.stopping.clone(),
        );
        tokio::spawn(tell_of_a_kept_worker(line.clone(), self.limits, ended));
        let pass = self.pass.clone();
        let serving = async move {
            let _ends = ends;
            let mut serving = pin!(serving);
            let serving = poll_fn(|context| {
                line.turns();
                let poll = serving.as_mut().poll(context);
                line.turns();
                poll
            });
            tokio::select! {
                biased;
                // Nobody else ends it when the API is given up while its loop blocks a worker. A stream ends with its
                // connection. It may have a last word for a node that stops, and this one does not stop.
                () = pass.is_over() => {}
                () = serving => {}
            }
        };
        self.silent.lock().insert(number, None);
        // Not under the lock: a runtime that ends drops the task right here, and the drop takes the lock.
        let task = self.tasks.spawn(serving);
        if let Some(silent) = self.silent.lock().get_mut(&number) {
            *silent = Some(task);
        }
    }

    /// Waits for the end of one connection, and for good when none is open.
    pub(crate) async fn one_ended(&mut self) {
        if self.tasks.join_next().await.is_none() {
            pending().await
        }
    }

    pub(crate) async fn all_ended(&mut self) {
        while self.tasks.join_next().await.is_some() {}
    }

    /// Ends every connection now.
    pub(crate) async fn cut(&mut self) {
        self.tasks.shutdown().await;
    }
}

/// Serves one connection to its end.
async fn serve(
    io: impl AsyncRead + AsyncWrite + Unpin,
    front: Arc<Front>,
    taken: Arc<Taken>,
    until_it_speaks: UntilItSpeaks,
    line: Line,
    limits: Limits,
    mut stopping: watch::Receiver<bool>,
) {
    let io = TokioIo::new(Patient::new(io, limits.write_time, line.clone()));
    let service = service_fn(|mut request: Request<Incoming>| {
        until_it_speaks.it_spoke();
        request.extensions_mut().insert(line.clone());
        let (front, taken) = (Arc::clone(&front), Arc::clone(&taken));
        async move {
            let sends =
                move |piece: &Frame<Bytes>| taken.sends(piece.data_ref().map_or(0, Bytes::len));
            let answer = front.answer(request).await;
            Ok::<_, Infallible>(answer.map(|body| body.inspect_frame(sends)))
        }
    });
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(limits.head_time)
        .keep_alive(false)
        .max_buf_size(MOST_HEAD_BYTES)
        .max_headers(MOST_HEAD_FIELDS);
    let out_of_time = async {
        sleep(limits.request_time).await;
        while line.is_stream() {
            sleep(limits.request_time).await;
        }
    };
    let mut connection = pin!(http.serve_connection(io, service));
    tokio::select! {
        // Whatever went wrong went wrong with this client, and it knows.
        _ = connection.as_mut() => return,
        () = out_of_time => return,
        _ = stopping.wait_for(|is_stopping| *is_stopping) => {}
    }
    connection.as_mut().graceful_shutdown();
    let _ = connection.await;
}

/// Tells when the connection of `line` does not come to an await past its deadline. Nobody can end it then: not its limit, and
/// not the end of the API. Its worker of the runtime is lost until it `ended`.
///
/// It has a task of its own, which goes on when the API is given up.
async fn tell_of_a_kept_worker(line: Line, limits: Limits, mut ended: oneshot::Receiver<()>) {
    let is_kept = async {
        sleep(limits.request_time).await;
        line.is_kept_for(limits.late_time).await;
    };
    tokio::select! {
        _ = &mut ended => return,
        () = is_kept => {}
    }
    let operation = line.operation();
    error!(
        operation,
        "a request keeps a worker of the runtime past its deadline"
    );
    let _ = ended.await;
    info!(
        operation,
        "a request that kept a worker of the runtime has ended, and the worker is free again"
    );
}

/// Says why to a connection that is not served, as far as it goes without waiting. Its request is not read.
fn refuse(stream: &TcpStream, problem: &Problem) {
    let body = problem.to_json();
    let wait = problem.retry_after().unwrap_or(1);
    let mut answer = format!(
        "HTTP/1.1 503 Service Unavailable\r\nContent-Type: {PROBLEM_JSON}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nRetry-After: {wait}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    answer.extend_from_slice(&body);
    let _ = stream.try_write(&answer);
}
