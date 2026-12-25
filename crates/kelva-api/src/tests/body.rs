//! How a body is read: what it takes, and where it ends.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::ops::Range;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;
use std::vec::IntoIter;

use axum::body::{Body, Bytes};
use axum::http::Request;
use axum::routing::on;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Frame, SizeHint};
use tokio::time::timeout;

use super::support::*;
use crate::body::read;
use crate::catalog::{Method, OPERATIONS, Operation};
use crate::door::body_too_large;
use crate::http::Front;
use crate::limits::Limits;
use crate::serve::patient::Line;

/// A body in pieces of these lengths. It says that it has as many bytes as a body can have, and falls silent after the last
/// piece unless it `ends`.
///
/// It fails the test when it is asked for a piece and somebody still has one from before.
struct Pieces {
    lengths: IntoIter<usize>,
    ends: bool,
    sent: usize,
    /// The body has one of it, and so does each piece for as long as it is there.
    count: Arc<()>,
}

struct Piece(Vec<u8>, #[expect(dead_code, reason = "it counts")] Arc<()>);

impl AsRef<[u8]> for Piece {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl hyper::body::Body for Pieces {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        assert_eq!(Arc::strong_count(&self.count), 1, "after {}", self.sent);
        let Some(length) = self.lengths.next() else {
            return if self.ends {
                Poll::Ready(None)
            } else {
                Poll::Pending
            };
        };
        let piece = Piece(
            bytes(self.sent..self.sent + length),
            Arc::clone(&self.count),
        );
        self.sent += length;
        Poll::Ready(Some(Ok(Frame::data(Bytes::from_owner(piece)))))
    }

    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(most() as u64)
    }
}

/// The bytes at these places of a body. No two pieces that are mixed up look right.
fn bytes(places: Range<usize>) -> Vec<u8> {
    places.map(|place| (place % 251) as u8).collect()
}

fn most() -> usize {
    Limits::default().body_bytes
}

/// `length` bytes in pieces of `piece`, with a shorter one at the end.
fn cut(length: usize, piece: usize, ends: bool) -> Pieces {
    let mut lengths = vec![piece; length / piece];
    lengths.extend(Some(length % piece).filter(|rest| *rest > 0));
    Pieces {
        lengths: lengths.into_iter(),
        ends,
        sent: 0,
        count: Arc::default(),
    }
}

#[tokio::test(start_paused = true)]
async fn a_body_takes_room_for_what_has_arrived_whatever_it_says_and_however_it_is_cut() {
    for most in [most(), most() - 1000] {
        for piece in [1, 7, 100, 5000, most] {
            for arrives in [0, 1, 100, 5000, most / 2 + 1, most - 1, most] {
                for ends in [true, false] {
                    let mut whole = Vec::new();
                    let body = Body::new(cut(arrives, piece, ends));
                    let read = timeout(Duration::from_secs(1), read(body, most, &mut whole)).await;
                    assert_eq!(read.is_ok_and(|read| read.is_ok()), ends);
                    let which = format!("{arrives} of {most} by {piece}");
                    assert!(whole == bytes(0..arrives), "{which}");
                    let room = whole.capacity();
                    assert!(room <= most.min(2 * arrives), "{room} for {which}");
                }
            }
        }
    }
}

#[tokio::test]
async fn a_byte_too_many_is_refused_in_the_same_words_whether_the_reader_counts_or_the_door() {
    for piece in [1, 100, 5000, most() + 1] {
        let body = || cut(most() + 1, piece, true);
        let at_the_door = Limited::new(body(), most());
        for body in [Body::new(body()), Body::new(at_the_door)] {
            let mut whole = Vec::new();
            let problem = read(body, most(), &mut whole).await.unwrap_err();
            assert_eq!(problem.to_json(), body_too_large(most()).to_json());
            assert!(whole.capacity() <= most(), "{piece}");
        }
    }
}

/// Whoever reads a body in another way has the limit of the door.
#[tokio::test]
async fn the_door_ends_a_body_at_its_limit_for_every_operation() {
    async fn collects(body: Body) -> &'static str {
        let body = body.collect().await;
        body.map_or("ended by the door", |_| "whole")
    }
    let site = Site::new();
    let app = Arc::clone(&Api::new(&site).app);
    let operation = Operation {
        method: Method::Post,
        route: |method| on(method, collects),
        ..OPERATIONS[0]
    };
    let address = SocketAddr::from(([127, 0, 0, 1], PORT));
    let front = Front::new(address, &Limits::default(), &[operation], app);
    for (length, expected) in [(most(), "whole"), (most() + 1, "ended by the door")] {
        let request = Request::post(operation.path)
            .header("Host", format!("localhost:{PORT}"))
            .header("Content-Type", "application/json")
            .extension(Line::default());
        let request = request.body(Full::from(vec![b' '; length])).unwrap();
        let answer = front.answer(request).await.into_body();
        assert_eq!(answer.collect().await.unwrap().to_bytes(), expected);
    }
}
