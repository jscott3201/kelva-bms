//! Who gets in. Each refusal is tried on a change that must not happen, and on reading.

use tokio::net::TcpListener;

use super::support::*;
use crate::serve::ServeError;

const CHANGE: &str = "/api/v0/tests/change";
const BODY: &str = r#"{"value": 1.5}"#;

/// A change with these header lines, which is right in all other things.
fn change(headers: &str) -> String {
    let length = BODY.len();
    format!("POST {CHANGE} HTTP/1.1\r\n{headers}Content-Length: {length}\r\n\r\n{BODY}")
}

/// A request to read points with these header lines.
fn read(headers: &str) -> String {
    format!("GET /api/v0/points HTTP/1.1\r\n{headers}\r\n")
}

const JSON: &str = "Content-Type: application/json\r\n";

fn host(host: &str) -> String {
    format!("Host: {host}\r\n")
}

/// Checks that neither the change nor the reading gets in with these header lines.
async fn refused(api: &mut Api, headers: &str, code: &str) {
    for request in [change(&format!("{headers}{JSON}")), read(headers)] {
        let answer = api.send(request).await;
        assert_eq!(answer.code(), code, "{headers}");
    }
    assert_eq!(changes(), 0, "{headers}");
}

#[tokio::test(start_paused = true)]
async fn a_change_gets_in_when_all_is_right() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let mut count = 0;
    for headers in [
        host("localhost:8470"),
        host("LOCALHOST:8470"),
        host("127.0.0.1:8470"),
        host("[::1]:8470"),
        host("localhost:8470") + "Origin: http://localhost:8470\r\n",
        host("127.0.0.1:8470") + "Origin: http://localhost:8470\r\nSec-Fetch-Site: same-origin\r\n",
        host("localhost:8470") + "Sec-Fetch-Site: none\r\n",
    ] {
        for json in [
            JSON,
            "Content-Type: application/json; charset=utf-8\r\n",
            "content-type: Application/JSON\r\n",
        ] {
            let answer = api.send(change(&format!("{headers}{json}"))).await;
            assert_eq!(answer.status, 200, "{headers}{json}");
            count += 1;
            assert_eq!(changes(), count);
        }
        assert_eq!(api.send(read(&headers)).await.status, 200, "{headers}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_name_that_leads_here_and_is_not_ours_is_refused() {
    let site = Site::new();
    let mut api = Api::new(&site);
    for name in [
        "",
        "localhost",
        "localhost:80",
        "localhost:8471",
        "localhost:",
        "localhost:08470",
        "localhost.:8470",
        "localhost:8470.attacker.example",
        "attacker.example",
        "attacker.example:8470",
        "localhost.attacker.example:8470",
        "localhost@attacker.example:8470",
        "attacker@localhost:8470",
        "127.0.0.1.attacker.example:8470",
        "127.1:8470",
        "127.0.0.2:8470",
        "0.0.0.0:8470",
        "2130706433:8470",
        "::1:8470",
        "[::]:8470",
        "[::ffff:127.0.0.1]:8470",
        "192.168.1.20:8470",
        "localhost:8470, attacker.example",
        "localhost:8470/",
    ] {
        refused(&mut api, &host(name), "foreign-host").await;
    }
    refused(&mut api, "", "foreign-host").await;
    let two = host("localhost:8470") + &host("localhost:8470");
    refused(&mut api, &two, "foreign-host").await;
    let two = host("localhost:8470") + &host("attacker.example");
    refused(&mut api, &two, "foreign-host").await;
}

#[tokio::test(start_paused = true)]
async fn a_request_line_that_names_another_host_is_refused() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let length = BODY.len();
    for (target, version) in [
        (format!("http://attacker.example{CHANGE}"), "1.1"),
        (format!("http://attacker.example:8470{CHANGE}"), "1.1"),
        (format!("http://localhost:8471{CHANGE}"), "1.1"),
        (format!("http://user@localhost:8470{CHANGE}"), "1.1"),
    ] {
        let request = format!(
            "POST {target} HTTP/{version}\r\nHost: localhost:{PORT}\r\n{JSON}Content-Length: {length}\r\n\r\n{BODY}"
        );
        assert_eq!(api.send(request).await.code(), "foreign-host", "{target}");
    }
    let tunnel =
        format!("CONNECT attacker.example:443 HTTP/1.1\r\nHost: localhost:{PORT}\r\n{JSON}\r\n");
    assert_eq!(api.send(tunnel).await.code(), "foreign-host");
    // The oldest HTTP has no Host header, and names nobody.
    let old = "GET /api/v0/points HTTP/1.0\r\n\r\n";
    assert_eq!(api.send(old).await.code(), "foreign-host");
    assert_eq!(changes(), 0);

    let own = format!(
        "GET http://localhost:{PORT}/api/v0/points HTTP/1.1\r\nHost: localhost:{PORT}\r\n\r\n"
    );
    assert_eq!(api.send(own).await.status, 200);
}

#[tokio::test(start_paused = true)]
async fn a_page_from_somewhere_else_is_refused() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let ours = host("localhost:8470");
    for origin in [
        "",
        "null",
        "http://attacker.example",
        "http://attacker.example:8470",
        "http://localhost",
        "http://localhost:3000",
        "https://localhost:8470",
        "http://localhost:8470/",
        "http://localhost:8470.attacker.example",
        "HTTP://localhost:8470",
        "localhost:8470",
        "file://",
        "http://localhost:8470 http://attacker.example",
        "http://localhost:8470, http://attacker.example",
    ] {
        let headers = format!("{ours}Origin: {origin}\r\n");
        refused(&mut api, &headers, "foreign-origin").await;
    }
    for lines in [
        "Origin: http://localhost:8470\r\nOrigin: http://attacker.example\r\n",
        "Sec-Fetch-Site: cross-site\r\n",
        // Another port of this machine is another server.
        "Sec-Fetch-Site: same-site\r\n",
        "Sec-Fetch-Site: \r\n",
        "Sec-Fetch-Site: none\r\nSec-Fetch-Site: cross-site\r\n",
        "Origin: http://localhost:8470\r\nSec-Fetch-Site: cross-site\r\n",
    ] {
        refused(&mut api, &format!("{ours}{lines}"), "foreign-origin").await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_change_that_is_not_sent_as_json_is_refused_before_anybody_reads_it() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let ours = host("localhost:8470");
    for kind in [
        "",
        "Content-Type: \r\n",
        // These three a page can send to anywhere without asking.
        "Content-Type: text/plain\r\n",
        "Content-Type: application/x-www-form-urlencoded\r\n",
        "Content-Type: multipart/form-data; boundary=x\r\n",
        "Content-Type: text/plain; application/json\r\n",
        "Content-Type: text/json\r\n",
        "Content-Type: application/jsonp\r\n",
        "Content-Type: application/problem+json\r\n",
        "Content-Type: application/json, text/plain\r\n",
        "Content-Type: application/json\r\nContent-Type: text/plain\r\n",
        "Content-Type: application/json\r\nContent-Type: application/json\r\n",
    ] {
        let answer = api.send(change(&format!("{ours}{kind}"))).await;
        assert_eq!(
            (answer.status, &*answer.code()),
            (415, "not-json"),
            "{kind}"
        );
    }
    // Whatever the method is, if it is not one that reads.
    for method in ["PUT", "PATCH", "DELETE", "OPTIONS", "FOO", "get"] {
        let request = format!("{method} {CHANGE} HTTP/1.1\r\n{ours}\r\n");
        assert_eq!(api.send(request).await.code(), "not-json", "{method}");
    }
    assert_eq!(changes(), 0);
}

#[tokio::test(start_paused = true)]
async fn no_answer_lets_a_foreign_page_read_it_or_a_cache_keep_it() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let ours = host("localhost:8470");
    let asking =
        "Access-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: content-type\r\n";
    let page = "Origin: http://attacker.example\r\n";
    for request in [
        read(&ours),
        read(&format!("{ours}{page}")),
        read(&host("attacker.example")),
        change(&format!("{ours}{JSON}")),
        change(&ours),
        format!("OPTIONS {CHANGE} HTTP/1.1\r\n{ours}{page}{asking}\r\n"),
        format!("OPTIONS {CHANGE} HTTP/1.1\r\n{ours}{JSON}{asking}\r\n"),
        format!("OPTIONS * HTTP/1.1\r\n{ours}{JSON}\r\n"),
        get("/nowhere"),
        get("/api/v0/tests/panic"),
        get("/api/v0/points?limit=0"),
    ] {
        let answer = api.send(&request).await;
        let mut names = answer.headers.iter().map(|(name, _)| name);
        assert!(
            !names.any(|name| name.starts_with("access-control")),
            "{request}"
        );
        assert_eq!(
            answer.header("cache-control"),
            Some("no-store"),
            "{request}"
        );
        assert_eq!(answer.header("x-content-type-options"), Some("nosniff"));
        let policy = answer.header("cross-origin-resource-policy");
        assert_eq!(policy, Some("same-origin"));
    }
}

#[tokio::test]
async fn the_node_serves_on_loopback_only() {
    let site = Site::new();
    for address in ["0.0.0.0:0", "[::]:0"] {
        let Ok(listener) = TcpListener::bind(address).await else {
            // This machine has no IPv6.
            assert_eq!(address, "[::]:0");
            continue;
        };
        let bound = listener.local_addr().unwrap();
        // It would end at once anyway, so nothing is served if it does not refuse.
        let served = crate::serve(listener, site.state(), std::future::ready(())).await;
        match served {
            Err(ServeError::NotLoopback(refused)) => assert_eq!(refused, bound),
            other => panic!("{other:?}"),
        }
    }
}
