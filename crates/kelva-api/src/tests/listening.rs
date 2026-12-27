//! A listener that fails, and one that is bound to another address than the usual.

use std::io;
use std::net::TcpListener as StdListener;
use std::time::Duration;

use axum::http::Request;
use kelva_base::supervision::{Heartbeat, ROUND};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep};

use super::support::*;
use crate::door::Door;
use crate::limits::Limits;
use crate::serve::{Listen, Parts, ServeError, Server};

/// A listener that fails at some times and waits for a connection at all others.
struct Flaky {
    began: Instant,
    fails: fn(f64) -> bool,
    /// It comes after so many seconds.
    connection: Option<(f64, TcpStream)>,
}

impl Listen for Flaky {
    async fn accept(&mut self) -> io::Result<TcpStream> {
        loop {
            let now = self.began.elapsed().as_secs_f64();
            if let Some((_, stream)) = self.connection.take_if(|(at, _)| *at <= now) {
                return Ok(stream);
            }
            if (self.fails)(now) {
                return Err(io::Error::other("no file handles"));
            }
            sleep(Duration::from_millis(50)).await;
        }
    }
}

fn flaky(
    site: &Site,
    fails: fn(f64) -> bool,
    connection: Option<(f64, TcpStream)>,
) -> Server<Flaky> {
    let address = ([127, 0, 0, 1], PORT).into();
    Server {
        listener: Flaky {
            began: Instant::now(),
            fails,
            connection,
        },
        parts: Parts::new(address, site.state(), Limits::default(), &operations()),
    }
}

/// Serves on such a listener for four minutes. Gives after how many seconds it gave up, if it did.
async fn gave_up_after(
    fails: fn(f64) -> bool,
    connection: Option<(f64, TcpStream)>,
) -> Option<f64> {
    let site = Site::new();
    let began = Instant::now();
    let server = flaky(&site, fails, connection);
    match server
        .run(Heartbeat::default(), sleep(Duration::from_secs(240)))
        .await
    {
        Ok(()) => None,
        Err(ServeError::Listener(error)) => {
            assert_eq!(error.to_string(), "no file handles");
            Some(began.elapsed().as_secs_f64())
        }
        Err(other) => panic!("{other}"),
    }
}

/// Nobody asks for an hour. Nothing says so of a listener that fails now and then either.
#[tokio::test(start_paused = true)]
async fn serving_shows_all_the_time_that_it_takes_connections() {
    let site = Site::new();
    let fails = |now: f64| now % 600.0 < 20.0;
    let server = flaky(&site, fails, None);
    let heartbeat = Heartbeat::default();
    let mut pulse = heartbeat.pulse();
    let hour = async {
        for second in 0..3600 {
            sleep(SECOND).await;
            let silence = pulse.look(SECOND);
            assert!(silence <= ROUND, "{silence:?} at {second}");
        }
    };
    server.run(heartbeat, hour).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn serving_ends_when_the_listener_has_done_nothing_but_fail_for_half_a_minute() {
    let after = gave_up_after(|_| true, None).await.unwrap();
    assert!((30.0..31.0).contains(&after), "{after}");
    let after = gave_up_after(|now| now > 100.0, None).await.unwrap();
    assert!((130.0..131.0).contains(&after), "{after}");
}

#[tokio::test(start_paused = true)]
async fn a_listener_that_fails_now_and_then_goes_on() {
    // For a moment, longer apart than the half minute and with no connection between.
    assert_eq!(gave_up_after(|now| now % 31.0 < 0.1, None).await, None);
    // For a moment, every few seconds.
    assert_eq!(gave_up_after(|now| now % 5.0 < 0.1, None).await, None);
    // For most of the time.
    assert_eq!(gave_up_after(|now| now % 31.0 < 28.0, None).await, None);
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_comes_shows_that_the_listener_works() {
    let listener = StdListener::bind("127.0.0.1:0").unwrap();
    let _client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (stream, _) = listener.accept().unwrap();
    stream.set_nonblocking(true).unwrap();
    let stream = TcpStream::from_std(stream).unwrap();
    let after = gave_up_after(|_| true, Some((20.0, stream))).await.unwrap();
    assert!((50.0..51.0).contains(&after), "{after}");
}

/// Whether a request to a node at `address` gets in that names this host, and one from a page of this host.
fn gets_in(address: &str, host: &str) -> bool {
    let door = Door::new(address.parse().unwrap(), &Limits::default());
    let is_let_in = |request: axum::http::request::Builder| {
        let (parts, ()) = request.body(()).unwrap().into_parts();
        door.check(&parts).is_ok()
    };
    let by_host = is_let_in(Request::builder().header("host", host));
    let own = address;
    let from_page = Request::builder()
        .header("host", own)
        .header("origin", format!("http://{host}"));
    assert_eq!(is_let_in(from_page), by_host, "{address} {host}");
    by_host
}

#[test]
fn a_node_on_another_loopback_address_goes_by_that_one_too() {
    for host in ["127.0.0.2:8470", "localhost:8470", "127.0.0.1:8470"] {
        assert!(gets_in("127.0.0.2:8470", host), "{host}");
    }
    for host in ["127.0.0.3:8470", "127.0.0.2", "127.0.0.2:80"] {
        assert!(!gets_in("127.0.0.2:8470", host), "{host}");
    }
    assert!(!gets_in("127.0.0.1:8470", "127.0.0.2:8470"));
}

#[test]
fn a_node_on_the_port_that_http_leaves_out_goes_by_names_without_one() {
    for host in ["localhost", "127.0.0.1", "[::1]", "127.0.0.2"] {
        assert!(gets_in("127.0.0.2:80", host), "{host}");
        assert!(gets_in("127.0.0.2:80", &format!("{host}:80")), "{host}");
        assert!(!gets_in("127.0.0.2:81", host), "{host}");
    }
    assert!(gets_in("[::1]:80", "[::1]"));
    assert!(!gets_in("127.0.0.2:80", "attacker.example"));
}
