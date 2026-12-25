//! The API without a port, and a client that asks it with the bytes of a request.

use std::collections::VecDeque;
use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::response::Response;
use axum::routing::on;
use serde_json::Value as Json;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream, duplex};
use tokio::sync::mpsc::Receiver;
use tokio::sync::watch;
use tokio::task::{AbortHandle, JoinHandle};

use super::Site;
use crate::app::{App, State};
use crate::catalog::{Effect, Method, OPERATIONS, Operation};
use crate::limits::Limits;
use crate::serve::Parts;
use crate::serve::connections::Connections;
use crate::serve::patient::Line;
use crate::stream::session;
use crate::tests::document;

/// The port that the API in memory believes it listens on.
pub const PORT: u16 = 8470;

/// The API with everything but a listener. Its connections are in memory, so it runs on the paused clock.
pub struct Api {
    pub app: Arc<App>,
    connections: Connections,
    desk: AbortHandle,
    stopping: watch::Sender<bool>,
}

impl Api {
    pub fn new(site: &Site) -> Self {
        Self::with(site, Limits::default())
    }

    pub fn with(site: &Site, limits: Limits) -> Self {
        Self::of(site.state(), limits)
    }

    pub fn of(state: State, limits: Limits) -> Self {
        let address = SocketAddr::from(([127, 0, 0, 1], PORT));
        let Parts {
            app,
            front,
            desk,
            stopping,
        } = Parts::new(address, state, limits, &operations());
        let connections = Connections::new(front, &app);
        let desk = tokio::spawn(desk.run(Arc::clone(&app))).abort_handle();
        Self {
            app,
            connections,
            desk,
            stopping,
        }
    }

    /// Opens a connection whose buffer holds this many bytes.
    pub fn connect(&mut self, buffer: usize) -> DuplexStream {
        let (client, server) = duplex(buffer);
        self.connections.start(server);
        client
    }

    /// Sends the bytes of a request and reads the answer to its end.
    pub async fn send(&mut self, request: impl AsRef<[u8]>) -> Answer {
        let connection = self.connect(1 << 20);
        exchange(connection, request.as_ref()).await
    }

    /// Gets a path, and checks that the answer is one that the OpenAPI document allows.
    pub async fn get(&mut self, path: &str) -> Answer {
        let answer = self.send(get(path)).await;
        document::check("get", path, &answer);
        answer
    }

    /// Posts a body to a path, and checks that the answer is one that the OpenAPI document allows, and that it
    /// allows the body too if the node took it.
    pub async fn post(&mut self, path: &str, key: Option<&str>, body: &Json) -> Answer {
        let answer = self.send(post(path, key, body)).await;
        document::check("post", path, &answer);
        if answer.status == 200 {
            document::check_body(path, body);
        }
        answer
    }

    /// Sends a request now, and leaves it to the caller when to wait for the answer.
    pub fn begin(&mut self, request: String) -> JoinHandle<Answer> {
        let connection = self.connect(1 << 20);
        tokio::spawn(async move { exchange(connection, request.as_bytes()).await })
    }

    pub async fn until_all_connections_ended(&mut self) {
        self.connections.all_ended().await;
    }

    /// Ends every connection now, also one whose task has not begun.
    pub async fn cut(&mut self) {
        self.connections.cut().await;
    }

    /// Ends what brings news to the streams, as a panic in it would.
    pub fn kill_the_desk(&self) {
        self.desk.abort();
    }

    pub fn stop(&self) {
        self.stopping.send_replace(true);
    }
}

pub fn get(path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: localhost:{PORT}\r\n\r\n")
}

pub fn post(path: &str, key: Option<&str>, body: &Json) -> String {
    let key = key.map(|key| format!("Idempotency-Key: {key}\r\n"));
    let (key, body) = (key.unwrap_or_default(), body.to_string());
    let length = body.len();
    format!(
        "POST {path} HTTP/1.1\r\nHost: localhost:{PORT}\r\n{key}Content-Type: application/json\r\n\
         Content-Length: {length}\r\n\r\n{body}"
    )
}

/// Sends a request and reads until the node closes the connection. The node may close it before it has read
/// everything.
pub async fn exchange(
    mut connection: impl AsyncRead + AsyncWrite + Unpin,
    request: &[u8],
) -> Answer {
    let _ = connection.write_all(request).await;
    let mut bytes = Vec::new();
    let _ = connection.read_to_end(&mut bytes).await;
    Answer::parse(&bytes)
}

/// An answer, taken apart.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn parse(bytes: &[u8]) -> Self {
        let end = bytes.windows(4).position(|four| four == b"\r\n\r\n");
        let end = end.unwrap_or_else(|| panic!("no answer: {:?}", String::from_utf8_lossy(bytes)));
        let mut lines = str::from_utf8(&bytes[..end]).unwrap().split("\r\n");
        let status = lines.next().unwrap().split(' ').nth(1).unwrap();
        let headers = lines.map(|line| line.split_once(": ").unwrap());
        let answer = Self {
            status: status.parse().unwrap(),
            headers: headers
                .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
                .collect(),
            body: bytes[end + 4..].to_vec(),
        };
        if answer.header("transfer-encoding") == Some("chunked") {
            let body = without_chunks(&answer.body);
            return Self { body, ..answer };
        }
        answer
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        let mut found = self.headers.iter().filter(|(found, _)| found == name);
        let value = found.next().map(|(_, value)| &**value);
        assert!(found.next().is_none(), "{name} is there twice");
        value
    }

    pub fn json(&self) -> Json {
        serde_json::from_slice(&self.body).unwrap()
    }

    /// The code of a problem document for which nothing was sent. Anything else fails the test.
    pub fn code(&self) -> String {
        let [code, sent, _] = self.problem();
        assert_eq!(sent, "no", "{code}");
        code
    }

    /// The code of a problem document, whether something was sent to a device, and which key to ask again with,
    /// or nothing.
    pub fn problem(&self) -> [String; 3] {
        assert_eq!(
            self.header("content-type"),
            Some("application/problem+json")
        );
        let problem = self.json();
        assert_eq!(problem["status"], self.status);
        let wait = problem["retry_after_s"].as_u64();
        let header = self.header("retry-after").map(|wait| wait.parse().unwrap());
        assert_eq!(wait, header);
        ["code", "sent_to_device", "ask_again_with"]
            .map(|name| problem[name].as_str().unwrap_or_default().to_owned())
    }
}

/// Takes the length lines out. A last chunk that is cut off is kept as far as it goes.
pub fn without_chunks(mut bytes: &[u8]) -> Vec<u8> {
    let mut whole = Vec::new();
    while let Some(line) = bytes.windows(2).position(|two| two == b"\r\n") {
        let length = str::from_utf8(&bytes[..line]).unwrap();
        let length = usize::from_str_radix(length, 16).unwrap();
        let chunk = &bytes[line + 2..];
        if length == 0 || chunk.len() < length {
            whole.extend_from_slice(&chunk[..length.min(chunk.len())]);
            break;
        }
        whole.extend_from_slice(&chunk[..length]);
        bytes = chunk.get(length + 2..).unwrap_or_default();
    }
    whole
}

/// The operations of the node, one that reads and one that changes something, which both panic, and one that blocks its
/// thread for as long as a test holds [`BLOCKS`].
pub fn operations() -> Vec<Operation> {
    let mut all = OPERATIONS.to_vec();
    for (method, effect) in [(Method::Get, Effect::Read), (Method::Post, Effect::Change)] {
        all.push(Operation {
            name: "tests.panic",
            method,
            path: "/api/v0/tests/panic",
            effect,
            parameters: &[],
            route: |method| on(method, panics),
            ..OPERATIONS[0]
        });
    }
    all.push(Operation {
        name: "tests.block",
        path: "/api/v0/tests/block",
        parameters: &[],
        route: |method| on(method, blocks),
        ..OPERATIONS[0]
    });
    all
}

async fn panics() -> Response {
    panic!("this is what the test is about")
}

/// Only one test holds it.
pub static BLOCKS: Mutex<()> = Mutex::new(());

async fn blocks() -> Response {
    drop(BLOCKS.lock());
    Response::default()
}

/// A stream as a client reads it.
pub struct Follower<Io = DuplexStream> {
    connection: Io,
    /// What came and is not a whole chunk yet.
    bytes: Vec<u8>,
    /// What came and was not asked for yet.
    waiting: VecDeque<Said>,
    pub status: u16,
    /// Everything that came, as it came.
    pub raw: Vec<u8>,
    /// The last id, as a client keeps it.
    pub last_id: Option<String>,
}

/// One message of a stream.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub id: Option<String>,
    pub event: String,
    pub data: Json,
}

impl<Io: AsyncRead + AsyncWrite + Unpin> Follower<Io> {
    /// Asks for the stream and reads the head of the answer.
    pub async fn new(connection: Io, host: &str, last_id: Option<&str>) -> Self {
        let last = last_id.map(|id| format!("Last-Event-ID: {id}\r\n"));
        let last = last.unwrap_or_default();
        let request = format!("GET /api/v0/stream HTTP/1.1\r\nHost: {host}\r\n{last}\r\n");
        let mut follower = Self::ask(connection, request.as_bytes()).await;
        follower.last_id = last_id.map(str::to_owned);
        follower
    }

    /// Sends this request for the stream and reads the head of the answer.
    pub async fn ask(mut connection: Io, request: &[u8]) -> Self {
        connection.write_all(request).await.unwrap();
        let mut follower = Self {
            connection,
            bytes: Vec::new(),
            waiting: VecDeque::new(),
            status: 0,
            raw: Vec::new(),
            last_id: None,
        };
        let head = loop {
            let found = follower
                .bytes
                .windows(4)
                .position(|four| four == b"\r\n\r\n");
            if let Some(end) = found {
                break end + 4;
            }
            assert!(follower.read().await, "the connection ended");
        };
        let answer = Answer::parse(&follower.bytes[..head]);
        follower.status = answer.status;
        if answer.status == 200 {
            assert_eq!(answer.header("content-type"), Some("text/event-stream"));
            assert_eq!(answer.header("cache-control"), Some("no-store"));
        }
        follower.bytes.drain(..head);
        follower
    }

    /// Reads what there is. False at the end of the connection.
    async fn read(&mut self) -> bool {
        let mut buffer = [0; 4096];
        let count = self.connection.read(&mut buffer).await.unwrap_or(0);
        self.bytes.extend_from_slice(&buffer[..count]);
        count > 0
    }

    /// Reads one byte, and nothing more. False at the end of the connection.
    pub async fn take_a_byte(&mut self) -> bool {
        self.connection.read_u8().await.is_ok()
    }

    /// The next message. `None` at the end of the stream.
    pub async fn next(&mut self) -> Option<Said> {
        while self.waiting.is_empty() {
            self.next_chunk().await?;
        }
        let said = self.waiting.pop_front()?;
        if said.id.is_some() {
            self.last_id.clone_from(&said.id);
        }
        Some(said)
    }

    /// Takes the next chunk apart. It holds one or more messages, and each of them whole.
    async fn next_chunk(&mut self) -> Option<()> {
        loop {
            let line = self.bytes.windows(2).position(|two| two == b"\r\n");
            if let Some(line) = line {
                let length = str::from_utf8(&self.bytes[..line]).unwrap();
                let length = usize::from_str_radix(length, 16).unwrap();
                if length == 0 {
                    return None;
                }
                let end = line + 2 + length;
                if self.bytes.len() >= end + 2 {
                    let chunk = self.bytes[line + 2..end].to_vec();
                    self.bytes.drain(..end + 2);
                    self.raw.extend_from_slice(&chunk);
                    // On the paused clock a test that waits in vain would run for ever.
                    assert!(self.raw.len() < 10_000_000, "what it waits for never comes");
                    self.waiting.extend(Said::all(&chunk));
                    return Some(());
                }
            }
            if !self.read().await {
                return None;
            }
        }
    }

    /// The next message, which has this name.
    pub async fn expect(&mut self, event: &str) -> Json {
        let said = self.next().await.unwrap_or_else(|| panic!("no {event}"));
        assert_eq!(said.event, event, "{said}");
        said.data
    }

    /// The next message that is not a heartbeat, which has this name.
    pub async fn expect_after_heartbeats(&mut self, event: &str) -> Json {
        loop {
            let said = self.next().await.unwrap_or_else(|| panic!("no {event}"));
            if said.event == event {
                return said.data;
            }
            assert_eq!(said.event, "heartbeat", "{said}");
        }
    }
}

impl Follower {
    pub async fn open(api: &mut Api, last_id: Option<&str>) -> Self {
        let connection = api.connect(1 << 20);
        Self::new(connection, &format!("localhost:{PORT}"), last_id).await
    }

    /// Asks with these header lines beside `Host`.
    pub async fn with_lines(connection: DuplexStream, lines: &[u8]) -> Self {
        let head = format!("GET /api/v0/stream HTTP/1.1\r\nHost: localhost:{PORT}\r\n");
        Self::ask(connection, &[head.as_bytes(), lines, b"\r\n"].concat()).await
    }
}

impl fmt::Display for Said {
    /// Only the beginning: a snapshot is long.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let data = self.data.to_string();
        let beginning: String = data.chars().take(200).collect();
        write!(f, "{} {:?} {beginning}", self.event, self.id)
    }
}

/// A stream without a connection between, to see each thing in the moment in which the stream says it.
pub struct Tap {
    pub words: Receiver<Bytes>,
    waiting: VecDeque<Said>,
}

impl Tap {
    pub async fn open(api: &Api, last_id: Option<&str>) -> Self {
        let last_id = last_id.map(str::as_bytes);
        let words = session::open(&api.app, last_id, Line::default()).await;
        Self {
            words: words.unwrap(),
            waiting: VecDeque::new(),
        }
    }

    /// All that is said next in one moment. `None` at the end of the stream.
    pub async fn next_all(&mut self) -> Option<Vec<Said>> {
        let words = self.words.recv().await?;
        Some(Said::all(&words))
    }

    /// The next message. `None` at the end of the stream.
    pub async fn next(&mut self) -> Option<Said> {
        if self.waiting.is_empty() {
            self.waiting = self.next_all().await?.into();
        }
        self.waiting.pop_front()
    }

    /// The next message, which has this name.
    pub async fn expect(&mut self, event: &str) -> Json {
        let said = self.next().await.unwrap_or_else(|| panic!("no {event}"));
        assert_eq!(said.event, event, "{said}");
        said.data
    }
}

impl Said {
    /// Every message in what was said at one time, and all of them as the OpenAPI document has them.
    pub fn all(words: &[u8]) -> Vec<Self> {
        let words = str::from_utf8(words).unwrap().strip_suffix("\n\n");
        let all: Vec<_> = words.unwrap().split("\n\n").map(Self::parse).collect();
        all.iter().for_each(document::check_message);
        all
    }

    /// Takes a message apart as the standard for Server-Sent Events says.
    fn parse(message: &str) -> Self {
        let mut said = Self {
            id: None,
            event: String::new(),
            data: Json::Null,
        };
        for line in message.split('\n') {
            match line.split_once(": ").unwrap() {
                ("id", id) => said.id = Some(id.to_owned()),
                ("event", event) => event.clone_into(&mut said.event),
                ("data", data) => said.data = serde_json::from_str(data).unwrap(),
                _ => panic!("{line:?}"),
            }
        }
        said
    }
}
