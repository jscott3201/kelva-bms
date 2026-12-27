//! Who gets in. Each refusal is tried on both changes, a command and a release, and on reading. Neither change may
//! reach the ledger: it keeps a row of every command that does.

use kelva_base::supervision::Heartbeat;
use serde_json::{Value as Json, json};
use tokio::net::TcpListener;

use super::support::*;
use crate::serve::ServeError;

/// A node with a claim in force, and somebody at its door.
struct Tried {
    building: Building,
    node: Node,
    claim: Json,
}

impl Tried {
    async fn new() -> Self {
        let (building, mut node) = Building::with_node().await;
        let claim = node.set("claim", 21.0).await;
        Self {
            building,
            node,
            claim,
        }
    }

    /// Where the fan is commanded, and where the claim is released. Each with a body that is right.
    fn changes(&self) -> [(String, Json); 2] {
        [
            (commands_of(point(FAN)), turn(true)),
            (
                format!("{}/release", path_of(&self.claim)),
                json!({"by": "Ada"}),
            ),
        ]
    }

    /// Checks that neither the changes nor the reading gets in with these header lines.
    async fn refused(&mut self, headers: &str, code: &str) {
        for (target, body) in self.changes() {
            let change = change(&target, &format!("{headers}{JSON}"), &body);
            let answer = self.node.api.send(change).await;
            assert_eq!(answer.code(), code, "{target} {headers}");
        }
        let answer = self.node.api.send(read(headers)).await;
        assert_eq!(answer.code(), code, "{headers}");
    }

    /// Checks that no change has reached the ledger or the device.
    async fn nothing_came_in(mut self) {
        assert_eq!(self.building.rows(), ["applied"]);
        assert_eq!(self.building.sent(), (1, 0));
        let now = self.node.look_up(&self.claim).await;
        assert_eq!(now["state"], json!({"is": "applied"}));
        assert_eq!(now["ending"], Json::Null);
    }
}

/// A change with these header lines, which is right in all other things.
fn change(target: &str, headers: &str, body: &Json) -> String {
    let body = body.to_string();
    let length = body.len();
    format!(
        "POST {target} HTTP/1.1\r\n{headers}Idempotency-Key: door\r\nContent-Length: {length}\r\n\r\n{body}"
    )
}

/// A request to read points with these header lines.
fn read(headers: &str) -> String {
    format!("GET /api/v0/points HTTP/1.1\r\n{headers}\r\n")
}

const JSON: &str = "Content-Type: application/json\r\n";

fn host(host: &str) -> String {
    format!("Host: {host}\r\n")
}

#[tokio::test(start_paused = true)]
async fn a_change_gets_in_when_all_is_right() {
    let Tried {
        building, mut node, ..
    } = Tried::new().await;
    let mut count = 1;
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
            let headers = format!("{headers}{json}");
            let command = change(&commands_of(point(FAN)), &headers, &turn(true));
            // Every command needs a key of its own.
            let command = command.replace("door", &format!("door-{count}"));
            let answer = node.api.send(command).await;
            assert_eq!(answer.status, 200, "{headers}");
            let target = format!("{}/release", path_of(&answer.json()));
            let release = change(&target, &headers, &json!({"by": "Ada"}));
            let answer = node.api.send(release).await;
            assert_eq!(answer.status, 200, "{headers}");
            assert_eq!(answer.json()["state"]["is"], "over");
            count += 1;
            assert_eq!(building.rows().len(), count);
        }
        let answer = node.api.send(read(&headers)).await;
        assert_eq!(answer.status, 200, "{headers}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_name_that_leads_here_and_is_not_ours_is_refused() {
    let mut tried = Tried::new().await;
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
        tried.refused(&host(name), "foreign_host").await;
    }
    tried.refused("", "foreign_host").await;
    let two = host("localhost:8470") + &host("localhost:8470");
    tried.refused(&two, "foreign_host").await;
    let two = host("localhost:8470") + &host("attacker.example");
    tried.refused(&two, "foreign_host").await;
    tried.nothing_came_in().await;
}

#[tokio::test(start_paused = true)]
async fn a_request_line_that_names_another_host_is_refused() {
    let mut tried = Tried::new().await;
    let headers = format!("{}{JSON}", host("localhost:8470"));
    for authority in [
        "attacker.example",
        "attacker.example:8470",
        "localhost:8471",
        "user@localhost:8470",
    ] {
        for (path, body) in tried.changes() {
            let target = format!("http://{authority}{path}");
            let request = change(&target, &headers, &body);
            let answer = tried.node.api.send(request).await;
            assert_eq!(answer.code(), "foreign_host", "{target}");
        }
    }
    let api = &mut tried.node.api;
    let tunnel =
        format!("CONNECT attacker.example:443 HTTP/1.1\r\nHost: localhost:{PORT}\r\n{JSON}\r\n");
    assert_eq!(api.send(tunnel).await.code(), "foreign_host");
    // The oldest HTTP has no Host header, and names nobody.
    let old = "GET /api/v0/points HTTP/1.0\r\n\r\n";
    assert_eq!(api.send(old).await.code(), "foreign_host");

    let own = format!(
        "GET http://localhost:{PORT}/api/v0/points HTTP/1.1\r\nHost: localhost:{PORT}\r\n\r\n"
    );
    assert_eq!(api.send(own).await.status, 200);
    tried.nothing_came_in().await;
}

#[tokio::test(start_paused = true)]
async fn a_page_from_somewhere_else_is_refused() {
    let mut tried = Tried::new().await;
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
        tried.refused(&headers, "foreign_origin").await;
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
        let headers = format!("{ours}{lines}");
        tried.refused(&headers, "foreign_origin").await;
    }
    tried.nothing_came_in().await;
}

#[tokio::test(start_paused = true)]
async fn a_change_that_is_not_sent_as_json_is_refused_before_anybody_reads_it() {
    let mut tried = Tried::new().await;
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
        for (target, body) in tried.changes() {
            let request = change(&target, &format!("{ours}{kind}"), &body);
            let answer = tried.node.api.send(request).await;
            assert_eq!(
                (answer.status, &*answer.code()),
                (415, "not_json"),
                "{target} {kind}"
            );
        }
    }
    // Whatever the method is, if it is not one that reads.
    for method in ["PUT", "PATCH", "DELETE", "OPTIONS", "FOO", "get"] {
        for (target, _) in tried.changes() {
            let request = format!("{method} {target} HTTP/1.1\r\n{ours}\r\n");
            let answer = tried.node.api.send(request).await;
            assert_eq!(answer.code(), "not_json", "{method}");
        }
    }
    tried.nothing_came_in().await;
}

#[tokio::test(start_paused = true)]
async fn no_answer_lets_a_foreign_page_read_it_or_a_cache_keep_it() {
    let mut tried = Tried::new().await;
    let [(command, on), (release, by)] = tried.changes();
    let ours = host("localhost:8470");
    let asking =
        "Access-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: content-type\r\n";
    let page = "Origin: http://attacker.example\r\n";
    for request in [
        read(&ours),
        read(&format!("{ours}{page}")),
        read(&host("attacker.example")),
        change(&command, &format!("{ours}{JSON}"), &on),
        change(&command, &format!("{ours}{JSON}"), &turn(false)),
        change(&command, &ours, &on),
        change(&release, &format!("{ours}{JSON}"), &by),
        get(&path_of(&tried.claim)),
        format!("OPTIONS {command} HTTP/1.1\r\n{ours}{page}{asking}\r\n"),
        format!("OPTIONS {command} HTTP/1.1\r\n{ours}{JSON}{asking}\r\n"),
        format!("OPTIONS * HTTP/1.1\r\n{ours}{JSON}\r\n"),
        get("/nowhere"),
        get("/api/v0/tests/panic"),
        get("/api/v0/points?limit=0"),
    ] {
        let answer = tried.node.api.send(&request).await;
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
        let served = crate::serve(
            listener,
            site.state(),
            Heartbeat::default(),
            std::future::ready(()),
        )
        .await;
        match served {
            Err(ServeError::NotLoopback(refused)) => assert_eq!(refused, bound),
            other => panic!("{other:?}"),
        }
    }
}
