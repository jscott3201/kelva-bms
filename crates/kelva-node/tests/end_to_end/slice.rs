//! The thin slice, from the device to the API and back, with the real binary.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use bacnet_types::primitives::PropertyValue;
use kelva_base::id::kind;
use kelva_bench_device::{ACTIVE, Point};
use rusqlite::{Connection, OpenFlags};
use rustix::process::Signal;
use serde_json::{Value as Json, json};

use crate::site::{LONG, PAUSE, Site, id};

/// The priority at which another system commands the fan: the controller's own schedule.
const SCHEDULE: u8 = 16;

/// How long the fault may take to show on the stream: the warm-up twice over, for a frame that comes late on a busy
/// machine and makes the program begin again. It takes 20 to 25 seconds when every frame is on time.
const FAULT_WITHIN: Duration = Duration::from_secs(60);

/// The stream of the API, as a client follows it.
struct Stream {
    answer: BufReader<TcpStream>,
    /// What came of the body and is not a whole message yet.
    text: String,
}

impl Stream {
    fn open(api: SocketAddr) -> Self {
        let mut stream = TcpStream::connect(api).unwrap();
        let request = format!("GET /api/v0/stream HTTP/1.1\r\nHost: {api}\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = BufReader::new(stream);
        let mut head = Vec::new();
        loop {
            let mut line = String::new();
            answer.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            head.push(line.trim_end().to_ascii_lowercase());
        }
        assert!(head[0].starts_with("http/1.1 200"), "{head:?}");
        assert!(
            head.contains(&"transfer-encoding: chunked".to_owned()),
            "{head:?}"
        );
        assert!(
            head.contains(&"content-type: text/event-stream".to_owned()),
            "{head:?}"
        );
        Self {
            answer,
            text: String::new(),
        }
    }

    /// The next message, with its name and its data. Waits until `until` at most.
    fn next(&mut self, until: Instant) -> (String, Json) {
        loop {
            if let Some((message, rest)) = self.text.split_once("\n\n") {
                let mut name = String::new();
                let mut data = Json::Null;
                for line in message.lines() {
                    if let Some(event) = line.strip_prefix("event: ") {
                        name = event.to_owned();
                    } else if let Some(json) = line.strip_prefix("data: ") {
                        data = serde_json::from_str(json).unwrap();
                    }
                }
                self.text = rest.to_owned();
                return (name, data);
            }
            let left = until.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "no whole message in time: {:?}", self.text);
            self.answer.get_ref().set_read_timeout(Some(left)).unwrap();
            let chunk = self.chunk();
            self.text += &chunk;
        }
    }

    /// One chunk of the body.
    fn chunk(&mut self) -> String {
        let mut size = String::new();
        self.answer.read_line(&mut size).unwrap();
        let size = usize::from_str_radix(size.trim_end(), 16).unwrap();
        assert!(size > 0, "the stream has ended");
        let mut chunk = vec![0; size + 2];
        self.answer.read_exact(&mut chunk).unwrap();
        assert!(chunk.ends_with(b"\r\n"));
        chunk.truncate(size);
        String::from_utf8(chunk).unwrap()
    }
}

/// The frame of a run from which on the rule may judge: the warm-up of 15 seconds is over after three frames of five.
const FIRST_JUDGED_FRAME: u64 = 3;

/// The claim with this id in the ledger: its state, slot, value, how its write came out, and why it is over.
fn ledger(site: &Site, claim: &str) -> String {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
    let store = Connection::open_with_flags(site.store(), flags).unwrap();
    let row = "SELECT concat_ws(' ', state, slot, value, outcome, over_cause) FROM points_claim \
               WHERE claim = ?1";
    store.query_row(row, [claim], |row| row.get(0)).unwrap()
}

/// A fan that is commanded on by another system and never proves, from before the node starts. The node shows the
/// values of the device, finds the fault after its warm-up and says so on the stream, writes the fan for a person and
/// lets it go, and ends in order with nothing of its own left on the device.
///
/// The write goes on during the warm-up, so that the whole takes 20 to 25 seconds: the rule runs each five seconds, its
/// first frame comes within the first five, and both its program and the fan's proof take 15 seconds.
#[tokio::test(flavor = "multi_thread")]
async fn the_slice_works_from_the_device_to_the_api_and_back() {
    let site = Site::new().await;
    site.device.hold_fan_status_off().await.unwrap();
    let fan = Point::SupplyFanCommand;
    site.device.write_slot(fan, SCHEDULE, ACTIVE).await.unwrap();
    let mut node = site.start();
    let began = Instant::now();
    let mut stream = Stream::open(node.api());
    let (name, snapshot) = stream.next(began + LONG);
    assert_eq!(name, "snapshot", "{snapshot}");
    assert_eq!(
        snapshot["points"].as_array().unwrap().len(),
        2,
        "{snapshot}"
    );

    // The values of the device, in the API.
    let on = |on: bool| json!({"kind": "boolean", "boolean": on});
    let points = [
        (fan, id::<kind::Point>(1), ACTIVE, on(true)),
        (
            Point::SupplyFanStatus,
            id(2),
            PropertyValue::Enumerated(0),
            on(false),
        ),
    ];
    for (point, id, device, api) in points {
        assert_eq!(site.device.value(point).await.unwrap(), device);
        let (code, answer) = node.get(&format!("/api/v0/points/{id}"));
        assert_eq!(code, 200, "{answer}");
        assert_eq!(answer["state"]["quality"], "ok", "{answer}");
        assert_eq!(answer["state"]["value"], api, "{answer}");
    }

    // A person's write lands in slot 8 and in the ledger, and is let go of: the slot is empty again, and the claim is
    // over because it was released, and for no other reason.
    let claim = node.turn_on_the_fan();
    assert!(site.fan_is_held().await);
    // The answer can come before the store has the outcome, when the disk is slow or busy just then.
    let applied = "applied 8 boolean:true applied";
    let end = Instant::now() + LONG;
    while ledger(&site, &claim) != applied {
        assert!(Instant::now() < end, "{}", ledger(&site, &claim));
        thread::sleep(PAUSE);
    }
    let (code, released) = node.release(&claim);
    assert_eq!(code, 200, "{released}");
    let end = Instant::now() + LONG;
    let over = "over 8 boolean:true applied released";
    while !site.fans_slot_is_empty().await || ledger(&site, &claim) != over {
        assert!(Instant::now() < end, "{}", ledger(&site, &claim));
        thread::sleep(PAUSE);
    }
    let (code, answer) = node.get(&format!("/api/v0/claims/{claim}"));
    assert_eq!(code, 200, "{answer}");
    let state = &answer["state"];
    assert_eq!(
        *state,
        json!({"is": "over", "cause": "released"}),
        "{answer}"
    );

    // The fault, after the warm-up. Until then the rule cannot judge, and never says that all is well.
    let mut said = Vec::new();
    let mut fault = Json::Null;
    while said.last().is_none_or(|says| says != "fault") {
        let (name, message) = stream.next(began + FAULT_WITHIN);
        if name == "fault_event" {
            let answer = &message["event"]["answer"];
            said.push(answer["says"].as_str().unwrap().to_owned());
            assert_eq!(message["event"]["rule"], "AHU-0039", "{message}");
            fault = message;
        }
    }
    let before = &said[..said.len() - 1];
    assert!(
        before.iter().all(|says| says == "not_evaluated"),
        "{said:?}"
    );
    // Also when the stream opened late, or a late frame made the program begin again.
    let frame = fault["event"]["run"]["frame"].as_u64().unwrap();
    assert!(frame >= FIRST_JUDGED_FRAME, "{fault}");

    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(site.fans_slot_is_empty().await);
    assert_eq!(site.device.priority_array(fan).await.unwrap()[15], ACTIVE);
    let last = node.log.last().unwrap();
    assert!(
        last.ends_with("INFO the node has stopped claims_left=0"),
        "{last}"
    );
    assert_eq!(node.complaints(), Vec::<&String>::new());

    // Whoever has nothing but the log can follow what the node did to the fan, and what its rule said.
    let of_the_write = node.lines_with(&claim).into_iter();
    let told: Vec<&str> = of_the_write
        .map(|line| line.split_once("  INFO ").unwrap().1)
        .collect();
    let ids = format!(
        "claim={claim} point={} level=\"operator\"",
        id::<kind::Point>(1)
    );
    let expected = [
        format!("a write is accepted {ids} reason_length=13 reason=\"Filter change\""),
        format!("a write is sent {ids} outcome=\"applied\""),
        format!("a write is to end {ids} cause=\"released\""),
        format!("a write has ended {ids} cause=\"released\" outcome=\"applied\""),
    ];
    assert_eq!(told, expected);
    let answers: Vec<&str> = (node.lines_with("a fault event is stored").into_iter())
        .map(|line| {
            line.split_once(" answer=\"")
                .unwrap()
                .1
                .trim_end_matches('"')
        })
        .collect();
    // The log may have more of them, from before the stream was open.
    assert!(
        answers.windows(said.len()).any(|told| told == said),
        "{answers:?} without {said:?}"
    );
    // The names of persons are in the store alone.
    assert!(node.lines_with("Ada").is_empty(), "{:#?}", node.log);
}
