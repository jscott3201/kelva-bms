//! What a caller can make the node hold or wait for, and where that ends.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::Instant;

use super::support::*;
use crate::limits::{Limits, MOST_HEAD_BYTES, MOST_HEAD_FIELDS};

fn change(body: &[u8]) -> Vec<u8> {
    let head = format!(
        "POST /api/v0/tests/change HTTP/1.1\r\nHost: localhost:{PORT}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    [head.as_bytes(), body].concat()
}

/// The head of a change whose body comes in pieces and says nothing of its length.
fn change_in_pieces() -> String {
    format!(
        "POST /api/v0/tests/change HTTP/1.1\r\nHost: localhost:{PORT}\r\n\
         Content-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n"
    )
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
            assert_eq!(answer.code(), "head-too-large");
        }
    }
    let long = "y".repeat(head_bytes);
    let answer = api.send(get(&format!("/api/v0/points?{long}"))).await;
    assert_eq!(answer.code(), "head-too-large");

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
    let site = Site::new();
    let mut api = Api::new(&site);
    let most = Limits::default().body_bytes;
    let body = |length: usize| {
        let mut body = br#"{"value": 1}"#.to_vec();
        body.resize(length, b' ');
        body
    };
    assert_eq!(api.send(change(&body(most))).await.status, 200);
    assert_eq!(changes(), 1);
    let answer = api.send(change(&body(most + 1))).await;
    assert_eq!((answer.status, &*answer.code()), (413, "body-too-large"));

    // It says how long it is and sends nothing. The answer does not wait for it.
    let huge = format!(
        "POST /api/v0/tests/change HTTP/1.1\r\nHost: localhost:{PORT}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        u64::MAX / 2
    );
    let began = Instant::now();
    assert_eq!(api.send(huge).await.code(), "body-too-large");
    assert!(began.elapsed() < Duration::from_secs(1));

    // It does not say how long it is.
    let piece = format!("1000\r\n{}\r\n", " ".repeat(0x1000));
    let pieces = change_in_pieces() + &piece.repeat(1000);
    assert_eq!(api.send(pieces).await.code(), "body-too-large");
    assert_eq!(changes(), 1);

    // Reading takes no body, and a long one is refused there too.
    let read = format!(
        "GET /api/v0/points HTTP/1.1\r\nHost: localhost:{PORT}\r\nContent-Length: 1000000\r\n\r\n"
    );
    assert_eq!(api.send(read).await.code(), "body-too-large");
}

#[tokio::test(start_paused = true)]
async fn a_body_has_this_long_to_arrive() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let mut whole = change(br#"{"value": 1}"#);
    whole.truncate(whole.len() - 1);
    let began = Instant::now();
    let answer = api.send(&whole).await;
    assert_eq!((answer.status, &*answer.code()), (408, "body-too-slow"));
    assert_eq!(began.elapsed(), Limits::default().body_time);
    assert_eq!(changes(), 0);

    // The rest never comes, because the caller is gone. Half a change is no change.
    let mut connection = api.connect(1 << 16);
    connection.write_all(&whole).await.unwrap();
    connection.shutdown().await.unwrap();
    let mut bytes = Vec::new();
    let _ = connection.read_to_end(&mut bytes).await;
    assert_eq!(changes(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_body_that_is_not_the_right_json_changes_nothing() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let deep = |open: &str, close: &str| {
        let levels = 8000;
        format!(
            "{{\"value\": {}{}}}",
            open.repeat(levels),
            close.repeat(levels)
        )
    };
    for body in [
        "",
        " ",
        "null",
        "[]",
        "1.5",
        "{}",
        r#"{"value": "1.5"}"#,
        r#"{"value": "NaN"}"#,
        r#"{"value": NaN}"#,
        r#"{"value": Infinity}"#,
        r#"{"value": -Infinity}"#,
        r#"{"value": 1e999}"#,
        r#"{"value": null}"#,
        r#"{"value": true}"#,
        r#"{"value": [1.5]}"#,
        r#"{"value": 1.5"#,
        r#"{"value": 1.5}}"#,
        r#"{"value": 1.5} {"value": 1.5}"#,
        r#"{"value": 1.5, "value": 1.5}"#,
        r#"{"value": 1.5, "secret-name": 1}"#,
        r#"{'value': 1.5}"#,
        r#"{"value": 0x10}"#,
        "\u{feff}{\"value\": 1.5}",
        &deep("[", "]"),
        &deep(r#"{"a":"#, "}"),
    ] {
        let answer = api.send(change(body.as_bytes())).await;
        let shown: String = body.chars().take(40).collect();
        assert_eq!(
            (answer.status, &*answer.code()),
            (400, "invalid-body"),
            "{shown}"
        );
        assert!(!answer.json().to_string().contains("secret-name"));
    }
    let answer = api.send(change(b"{\"value\": \"\xff\xfe\"}")).await;
    assert_eq!(answer.code(), "invalid-body");
    assert_eq!(changes(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_connection_carries_one_request() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let mut two = change(br#"{"value": 1}"#);
    two.extend(change(br#"{"value": 2}"#));
    let answer = api.send(&two).await;
    // Everything after the first answer would be in its body.
    assert_eq!(answer.body, b"changed");
    assert_eq!(answer.header("connection"), Some("close"));
    assert_eq!(changes(), 1);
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
    let answer = api.send(get("/api/v0/tests/panic")).await;
    assert_eq!((answer.status, &*answer.code()), (500, "internal"));
    let said = String::from_utf8(answer.body).unwrap();
    assert!(!said.contains("what the test is about"), "{said}");
    assert_eq!(api.get("/api/v0/points").await.status, 200);
}
