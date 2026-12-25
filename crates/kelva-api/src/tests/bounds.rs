//! What a caller can make the node hold or wait for, and where that ends.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::Instant;

use super::support::*;
use crate::limits::{Limits, MOST_HEAD_BYTES, MOST_HEAD_FIELDS};

/// The head of a command for the fan, with this line on the length of the body.
fn head(length: &str) -> String {
    let path = commands_of(point(FAN));
    format!(
        "POST {path} HTTP/1.1\r\nHost: localhost:{PORT}\r\nIdempotency-Key: bounds\r\n\
         Content-Type: application/json\r\n{length}\r\n\r\n"
    )
}

fn change(body: &[u8]) -> Vec<u8> {
    let head = head(&format!("Content-Length: {}", body.len()));
    [head.as_bytes(), body].concat()
}

#[tokio::test(start_paused = true)]
async fn a_head_may_have_this_many_bytes_and_headers_and_no_more() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let Limits {
        head_bytes,
        head_fields,
        ..
    } = Limits::default();
    let host = format!("localhost:{PORT}");
    // The path, the name and the value of Host, and the name of the other header.
    let others = "/api/v0/points".len() + "host".len() + host.len() + "x".len();
    for (length, status) in [(head_bytes - others, 200), (head_bytes - others + 1, 431)] {
        let long = "y".repeat(length);
        let request = format!("GET /api/v0/points HTTP/1.1\r\nHost: {host}\r\nX: {long}\r\n\r\n");
        let answer = api.send(request).await;
        assert_eq!(answer.status, status);
        if status == 431 {
            assert_eq!(answer.code(), "head_too_large");
        }
    }
    let long = "y".repeat(head_bytes);
    let answer = api.send(get(&format!("/api/v0/points?{long}"))).await;
    assert_eq!(answer.code(), "head_too_large");

    for (count, status) in [(head_fields - 1, 200), (head_fields, 431)] {
        let lines = "X: y\r\n".repeat(count);
        let request = format!("GET /api/v0/points HTTP/1.1\r\nHost: {host}\r\n{lines}\r\n");
        assert_eq!(api.send(request).await.status, status, "{count}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_head_past_all_bounds_is_not_even_read() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let host = format!("Host: localhost:{PORT}\r\n");
    for request in [
        format!(
            "GET /api/v0/points HTTP/1.1\r\n{host}{}\r\n",
            "X: y\r\n".repeat(MOST_HEAD_FIELDS)
        ),
        format!(
            "GET /api/v0/points HTTP/1.1\r\n{host}X: {}\r\n\r\n",
            "y".repeat(4 * MOST_HEAD_BYTES)
        ),
        // It never ends.
        format!("GET /{}", "y".repeat(10 * MOST_HEAD_BYTES)),
    ] {
        let answer = api.send(request).await;
        assert!([414, 431].contains(&answer.status), "{}", answer.status);
        assert!(answer.body.is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn what_is_no_request_gets_no_more_than_a_status() {
    let site = Site::new();
    let mut api = Api::new(&site);
    for request in [
        &b"\0\0\0\0\r\n\r\n"[..],
        b"hello\r\n\r\n",
        b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03\r\n\r\n",
        b"GET /api/v0/points\r\n\r\n",
        b"GET  /api/v0/points HTTP/1.1\r\n\r\n",
        b"GET /api/v0/points HTTP/1.1\r\nHost localhost\r\n\r\n",
        b"GET /api/v0/points HTTP/1.1\r\nHost: localhost:8470\r\nContent-Length: x\r\n\r\n",
    ] {
        let answer = api.send(request).await;
        let text = String::from_utf8_lossy(request);
        assert_eq!((answer.status, answer.body.len()), (400, 0), "{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_does_not_say_what_it_wants_is_closed() {
    let site = Site::new();
    let mut api = Api::new(&site);
    for beginning in [
        "",
        "GET /api/v0/points HTTP/1.1\r\nHost: localhost:8470\r\n",
    ] {
        let mut connection = api.connect(1 << 16);
        connection.write_all(beginning.as_bytes()).await.unwrap();
        let began = Instant::now();
        let mut rest = Vec::new();
        connection.read_to_end(&mut rest).await.unwrap();
        assert!(rest.is_empty());
        let waited = began.elapsed();
        let most = Limits::default().head_time;
        assert!(
            (most..most + Duration::from_millis(50)).contains(&waited),
            "{waited:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_head_that_comes_a_byte_at_a_time_has_no_longer_for_that() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let (mut from_node, mut to_node) = tokio::io::split(api.connect(1 << 16));
    let began = Instant::now();
    let drip = tokio::spawn(async move {
        while to_node.write_all(b"x").await.is_ok() {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
    let mut rest = Vec::new();
    from_node.read_to_end(&mut rest).await.unwrap();
    assert!(began.elapsed() <= Limits::default().head_time + Duration::from_secs(1));
    drip.abort();
}

#[tokio::test(start_paused = true)]
async fn a_body_may_be_this_long_and_no_longer() {
    let (building, mut node) = Building::with_node().await;
    let api = &mut node.api;
    let most = Limits::default().body_bytes;
    let body = |length: usize| {
        let mut body = turn(true).to_string().into_bytes();
        body.resize(length, b' ');
        body
    };
    assert_eq!(api.send(change(&body(most))).await.status, 200);
    assert_eq!(building.rows().len(), 1);
    let answer = api.send(change(&body(most + 1))).await;
    assert_eq!((answer.status, &*answer.code()), (413, "body_too_large"));

    // It says how long it is and sends nothing. The answer does not wait for it.
    let huge = head(&format!("Content-Length: {}", u64::MAX / 2));
    let began = Instant::now();
    assert_eq!(api.send(huge).await.code(), "body_too_large");
    assert!(began.elapsed() < Duration::from_secs(1));

    // It does not say how long it is.
    let piece = format!("1000\r\n{}\r\n", " ".repeat(0x1000));
    let pieces = head("Transfer-Encoding: chunked") + &piece.repeat(1000);
    assert_eq!(api.send(pieces).await.body, answer.body);
    assert_eq!(building.rows().len(), 1);

    // Reading takes no body, and a long one is refused there too.
    let read = format!(
        "GET /api/v0/points HTTP/1.1\r\nHost: localhost:{PORT}\r\nContent-Length: 1000000\r\n\r\n"
    );
    assert_eq!(api.send(read).await.code(), "body_too_large");
}

#[tokio::test(start_paused = true)]
async fn the_longest_body_is_the_same_command_however_it_is_cut() {
    let (building, mut node) = Building::with_node().await;
    let mut body = turn(true).to_string().into_bytes();
    body.resize(Limits::default().body_bytes, b' ');
    let whole = node.api.send(change(&body)).await;
    assert_eq!(whole.status, 200);
    for size in [1, 7, 100, 5000] {
        let mut chunked = head("Transfer-Encoding: chunked").into_bytes();
        for chunk in body.chunks(size) {
            chunked.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
            chunked.extend_from_slice(&[chunk, b"\r\n"].concat());
        }
        // The line behind the last chunk is no part of the body.
        chunked.extend_from_slice(b"0\r\nX: y\r\n\r\n");
        // They have the same key, so the node does nothing again and gives the first answer.
        assert_eq!(node.api.send(chunked).await.body, whole.body, "{size}");
        let mut connection = node.api.connect(1 << 16);
        for piece in change(&body).chunks(size) {
            connection.write_all(piece).await.unwrap();
            tokio::task::yield_now().await;
        }
        let mut answer = Vec::new();
        connection.read_to_end(&mut answer).await.unwrap();
        assert_eq!(Answer::parse(&answer).body, whole.body, "{size}");
    }
    assert_eq!(building.rows().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_body_has_this_long_to_arrive() {
    let (building, mut node) = Building::with_node().await;
    let api = &mut node.api;
    let mut whole = change(turn(true).to_string().as_bytes());
    whole.truncate(whole.len() - 1);
    let began = Instant::now();
    let answer = api.send(&whole).await;
    assert_eq!((answer.status, &*answer.code()), (408, "body_too_slow"));
    let most = Limits::default().body_time;
    assert!((most..most + Duration::from_millis(2)).contains(&began.elapsed()));

    // The rest never comes, because the caller is gone. Half a change is no change.
    let mut connection = api.connect(1 << 16);
    connection.write_all(&whole).await.unwrap();
    connection.shutdown().await.unwrap();
    let mut bytes = Vec::new();
    let _ = connection.read_to_end(&mut bytes).await;
    tokio::time::sleep(SECOND).await;
    assert_eq!(building.rows().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_command_and_a_release_wait_as_long_for_a_body_that_never_starts_as_for_one_that_stops() {
    let (_building, mut node) = Building::with_node().await;
    let claim = node.set("claim", 21.0).await;
    let body = turn(true).to_string();
    let command = String::from_utf8(change(body.as_bytes())).unwrap();
    let release = format!("{}/release", path_of(&claim));
    let release = command.replace(&commands_of(point(FAN)), &release);
    let most = Limits::default().body_time;
    for request in [command, release] {
        for missing in [body.len(), 1] {
            let began = Instant::now();
            let answer = node.api.send(&request[..request.len() - missing]).await;
            assert_eq!((answer.status, &*answer.code()), (408, "body_too_slow"));
            let waited = began.elapsed();
            let expected = most..most + Duration::from_millis(2);
            assert!(expected.contains(&waited), "{waited:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_caller_whose_body_breaks_off_is_told_that_it_did_not_arrive_whole() {
    let (building, mut node) = Building::with_node().await;
    let body = turn(true).to_string();
    let short = change(body.as_bytes());
    let chunk = format!("{:x}\r\n{body}\r\n", body.len());
    for request in [
        short[..short.len() - 1].to_vec(),
        (head("Transfer-Encoding: chunked") + &chunk).into_bytes(),
    ] {
        let mut connection = node.api.connect(1 << 16);
        connection.write_all(&request).await.unwrap();
        connection.shutdown().await.unwrap();
        let answer = exchange(connection, b"").await;
        assert_eq!((answer.status, &*answer.code()), (400, "invalid_body"));
        let detail = &answer.json()["detail"];
        assert_eq!(*detail, "The body did not arrive whole.");
    }
    assert_eq!(building.rows().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_body_that_comes_a_byte_at_a_time_has_no_longer_for_that() {
    let (building, mut node) = Building::with_node().await;
    let (mut from_node, mut to_node) = tokio::io::split(node.api.connect(1 << 16));
    let body = turn(true).to_string();
    let head = head(&format!("Content-Length: {}", body.len()));
    to_node.write_all(head.as_bytes()).await.unwrap();
    let began = Instant::now();
    let drip = tokio::spawn(async move {
        for byte in body.bytes() {
            let _ = to_node.write_all(&[byte]).await;
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    });
    let mut answer = Vec::new();
    from_node.read_to_end(&mut answer).await.unwrap();
    drip.abort();
    assert_eq!(Answer::parse(&answer).code(), "body_too_slow");
    assert!(began.elapsed() <= Limits::default().body_time + Duration::from_secs(1));
    assert_eq!(building.rows().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_body_that_is_not_the_right_json_changes_nothing() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("claim", 21.0).await;
    let api = &mut node.api;
    let deep = |open: &str, close: &str| {
        let levels = 8000;
        format!(
            "{{\"value\": {}{}}}",
            open.repeat(levels),
            close.repeat(levels)
        )
    };
    let command = turn(true).to_string();
    let twice = command.replacen('{', r#"{"by": "Eve", "#, 1);
    let secret = command.replacen('{', r#"{"secret-name": 1, "#, 1);
    // The parts of a command in their order, and those of a release.
    let listed =
        r#"[{"kind": "boolean", "boolean": true}, "operator", "Ada", "Filter change", null]"#;
    let inside = command.replacen(r#""boolean":true"#, r#""boolean":true,"secret-name":1"#, 1);
    assert_ne!(inside, command);
    for body in [
        &*twice,
        &secret,
        &inside,
        &command[..command.len() - 1],
        &format!("{command}}}"),
        &format!("{command}{command}"),
        &format!("\u{feff}{command}"),
        &command.replace("true", "1"),
        &command.replace("true", r#""true""#),
        &command.replace("true", "null"),
        &command.replace('"', "'"),
        "",
        " ",
        "null",
        "[]",
        listed,
        r#"["Ada", null]"#,
        "1.5",
        "{}",
        &deep("[", "]"),
        &deep(r#"{"a":"#, "}"),
    ] {
        let release = format!("{}/release", path_of(&claim));
        let release = String::from_utf8(change(body.as_bytes()))
            .unwrap()
            .replace(&commands_of(point(FAN)), &release);
        for request in [change(body.as_bytes()), release.into_bytes()] {
            let answer = api.send(request).await;
            let shown: String = body.chars().take(200).collect();
            assert_eq!(
                (answer.status, &*answer.code()),
                (400, "invalid_body"),
                "{shown}"
            );
            assert!(!answer.json().to_string().contains("secret-name"));
        }
    }
    let answer = api.send(change(b"{\"by\": \"\xff\xfe\"}")).await;
    assert_eq!(answer.code(), "invalid_body");
    assert_eq!(building.rows(), ["applied"]);
    assert_eq!(building.sent(), (1, 0));
}

/// JSON has no way to write what is no number, so these never get as far as the ledger.
#[tokio::test(start_paused = true)]
async fn a_number_that_is_none_or_too_large_is_no_json() {
    let (building, mut node) = Building::with_node().await;
    let path = commands_of(point(SETPOINT));
    for number in [
        "NaN",
        "Infinity",
        "-Infinity",
        "1e999",
        "\"NaN\"",
        "\"21\"",
        "0x10",
        "021",
        "[21]",
        "null",
        "true",
    ] {
        let request = post(&path, Some("a"), &to(21.5)).replace("21.5", number);
        let length = to(21.5).to_string().len();
        let right = length - "21.5".len() + number.len();
        let request = request.replace(
            &format!("Content-Length: {length}"),
            &format!("Content-Length: {right}"),
        );
        assert_eq!(
            api_code(&mut node, request).await,
            "invalid_body",
            "{number}"
        );
    }
    assert_eq!(building.rows().len(), 0);
}

async fn api_code(node: &mut Node, request: String) -> String {
    node.api.send(request).await.code()
}

#[tokio::test(start_paused = true)]
async fn a_connection_carries_one_request() {
    let (building, mut node) = Building::with_node().await;
    let mut two = change(turn(true).to_string().as_bytes());
    let second = change(turn(false).to_string().as_bytes());
    let second = String::from_utf8(second).unwrap();
    two.extend(second.replace("bounds", "second").into_bytes());
    let answer = node.api.send(&two).await;
    // Everything after the first answer would be in its body.
    assert_eq!(answer.json()["value"]["boolean"], true);
    assert_eq!(answer.header("connection"), Some("close"));
    tokio::time::sleep(SECOND).await;
    assert_eq!(building.rows().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_caller_that_takes_nothing_is_cut_off() {
    let site = Site::new();
    let mut api = Api::new(&site);
    // It asks, and takes not one byte of an answer that does not fit into the buffer.
    let mut connection = api.connect(64);
    let request = get("/api/v0/points");
    let mut sent = request.as_bytes();
    while !sent.is_empty() {
        let count = connection.write(sent).await.unwrap();
        sent = &sent[count..];
    }
    let began = Instant::now();
    api.until_all_connections_ended().await;
    let waited = began.elapsed();
    let most = Limits::default().write_time;
    assert!(
        (most..most + Duration::from_secs(1)).contains(&waited),
        "{waited:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_caller_that_takes_a_little_now_and_then_does_not_hold_its_connection_for_good() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let mut connection = api.connect(64);
    let request = get("/api/v0/points");
    let (mut from_node, mut to_node) = tokio::io::split(&mut connection);
    to_node.write_all(request.as_bytes()).await.unwrap();
    let began = Instant::now();
    let mut byte = [0];
    while from_node.read(&mut byte).await.unwrap_or(0) > 0 {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let most = Limits::default().request_time;
    // What was in the buffer when it was cut can still be read.
    let longest = most + Duration::from_secs(70);
    assert!(
        (most..longest).contains(&began.elapsed()),
        "{:?}",
        began.elapsed()
    );
    api.until_all_connections_ended().await;
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_says_nothing_is_closed_at_once_when_the_node_stops() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let _silent = api.connect(1 << 16);
    // This one waits for its answer, and gets it.
    let request = get("/api/v0/events");
    let hanging = api.app.events.hang().await;
    let mut asking = api.connect(1 << 16);
    asking.write_all(request.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let began = Instant::now();
    api.stop();
    drop(hanging);
    api.until_all_connections_ended().await;
    assert_eq!(began.elapsed(), Duration::ZERO);
    let mut answer = Vec::new();
    asking.read_to_end(&mut answer).await.unwrap();
    assert_eq!(Answer::parse(&answer).status, 200);
}

#[tokio::test(start_paused = true)]
async fn a_panic_is_an_answer_and_the_next_request_is_served() {
    let site = Site::new();
    let mut api = Api::new(&site);
    // Nobody knows how far a change got.
    let change = post("/api/v0/tests/panic", None, &turn(true));
    for (request, expected) in [
        (get("/api/v0/tests/panic"), ["internal", "no", ""]),
        (change, ["internal", "unknown", "same_key"]),
    ] {
        let answer = api.send(request).await;
        assert_eq!(
            (answer.status, answer.problem()),
            (500, expected.map(str::to_owned))
        );
        let said = String::from_utf8(answer.body).unwrap();
        assert!(!said.contains("what the test is about"), "{said}");
    }
    assert_eq!(api.get("/api/v0/points").await.status, 200);
}
