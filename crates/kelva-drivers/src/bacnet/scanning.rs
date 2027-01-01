//! The question who is there, and what is heard while it waits for answers.

use std::pin::pin;
use std::time::Duration;

use bacnet_client::client::{DeviceEvent, DeviceEventKind};
use bacnet_ops::device::Discovered;
use bacnet_ops::{DeviceAddress, Discover, OpsError};
use bacnet_transport::port::TransportPort;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::time::timeout;

use super::board::{Board, Call};
use super::connection::{Connection, Why};
use crate::contract::{CallError, Outcome};

/// Asks `question` as a part of `call`, for `longest` at the most. The board hears of another device at
/// the configured address as [`listen`] tells.
///
/// The stack goes on to wait for answers over a link that hears nothing any more, and then gives what it
/// has. That would read as if nobody else were there, so such a scan fails at once, whatever it has found.
///
/// # Errors
///
/// How the call ended, and what its caller is told.
pub(super) async fn discover<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    call: &Call<'_>,
    question: Discover,
    longest: Duration,
) -> Result<Vec<Discovered>, (Outcome, CallError)> {
    let client = &connection.client;
    let events = client.device_events();
    let own_network = || client.low_level().network_number();
    let question = async {
        let asked = timeout(longest, call.charge(client.discover(question)));
        let found = tokio::select! {
            biased;
            _ = client.receive_ended() => {
                return Err((Outcome::LinkFailed, CallError::LinkFailed));
            }
            found = asked => found,
        };
        let found = found.map_err(|_| (Outcome::Abandoned, CallError::TookTooLong))?;
        found.map_err(|error: OpsError| {
            let why = Why::of(&error);
            (why.outcome(), why.into())
        })
    };
    listen(board, events, own_network, question).await
}

/// Waits for the result of `question`, and tells the board of another device at the configured address
/// as soon as one of `events` is of it. It does not wait for the result with that: by then the configured
/// device may have answered a regular read, which is newer.
///
/// The result comes before any event, so that a flood of announcements, which anyone can send, does not
/// keep the scan from its end. What waits then is still heard, and no more than that.
///
/// `own_network` gives the number of the local network, if it is known.
async fn listen<E>(
    board: &Board,
    mut events: Receiver<DeviceEvent>,
    own_network: impl Fn() -> Option<u16>,
    question: impl Future<Output = Result<Vec<Discovered>, E>>,
) -> Result<Vec<Discovered>, E> {
    let configured = &board.settings;
    let is_another = |address: &DeviceAddress, instance| {
        *address == configured.address && instance != configured.identity.instance_number()
    };
    let hear = |event: &DeviceEvent| {
        let instance = event.device.object_identifier.instance_number();
        // In the form that the result of a scan has.
        let address = DeviceAddress::of(&event.device).map(|one| one.localized(own_network()));
        let is_there = event.kind != DeviceEventKind::Lost;
        if is_there && address.is_some_and(|address| is_another(&address, instance)) {
            board.found_another(board.mark(), Some(instance));
        }
    };
    let mut question = pin!(question);
    // The stack keeps few events for whoever listens. This is the mark until which some were missed.
    let mut missed = None;
    let found = loop {
        let event = tokio::select! {
            biased;
            found = &mut question => break found,
            event = events.recv() => event,
        };
        match event {
            Ok(event) => hear(&event),
            Err(RecvError::Lagged(_)) => missed = Some(board.mark()),
            Err(RecvError::Closed) => break question.await,
        }
    };
    for _ in 0..events.len() {
        match events.try_recv() {
            Ok(event) => hear(&event),
            Err(TryRecvError::Lagged(_)) => missed = Some(board.mark()),
            Err(TryRecvError::Empty | TryRecvError::Closed) => break,
        }
    }
    let found = found?;
    // Whatever was missed is in the result.
    let mut all = found.iter();
    let another = all.find(|found| is_another(&found.address, found.instance));
    if let (Some(until), Some(another)) = (missed, another) {
        board.found_another(until, Some(another.instance));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::UNIX_EPOCH;

    use bacnet_client::discovery::DiscoveredDevice;
    use bacnet_types::enums::{ObjectType, Segmentation};
    use bacnet_types::primitives::ObjectIdentifier;
    use kelva_base::clock::SimulatedClock;
    use tokio::sync::{broadcast, oneshot};
    use tokio::task::yield_now;

    use super::*;
    use crate::bacnet::board::tests::{answer, board};
    use crate::contract::DownReason;

    const REPLACED: Option<DownReason> = Some(DownReason::Replaced);

    /// What a scan here comes to. None of them fails.
    type Found = Result<Vec<Discovered>, CallError>;

    /// An announcement of the device `instance`, from the configured address or from a neighbour.
    fn announced(board: &Board, instance: u32, is_neighbour: bool) -> DeviceEvent {
        let mut mac = board.settings.address.mac().to_vec();
        mac[5] ^= u8::from(is_neighbour);
        let device = DiscoveredDevice {
            object_identifier: ObjectIdentifier::new(ObjectType::DEVICE, instance).unwrap(),
            mac_address: mac.as_slice().into(),
            max_apdu_length: 1476,
            segmentation_supported: Segmentation::SEGMENTED_BOTH,
            max_segments_accepted: None,
            vendor_id: 999,
            last_seen: std::time::Instant::now(),
            last_announced: None,
            source_network: None,
            source_address: None,
        };
        let kind = DeviceEventKind::Discovered;
        DeviceEvent { kind, device }
    }

    /// The result of a scan that heard `event`.
    fn found(event: DeviceEvent) -> Vec<Discovered> {
        vec![Discovered {
            address: DeviceAddress::of(&event.device).unwrap(),
            instance: event.device.object_identifier.instance_number(),
            duplicate: false,
            entry: event.device,
        }]
    }

    #[tokio::test]
    async fn another_device_is_told_of_at_once_and_its_end_tells_nothing_again() {
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let (stack, events) = broadcast::channel(4);
        let question = async {
            stack.send(announced(&board, 7, true)).unwrap();
            yield_now().await;
            assert_eq!(board.lost(), None);
            stack.send(announced(&board, 7, false)).unwrap();
            yield_now().await;
            assert_eq!(board.lost(), REPLACED);
            assert!(board.answered(answer(&board), &[]));
            stack.send(announced(&board, 7, true)).unwrap();
            yield_now().await;
            Found::Ok(found(announced(&board, 7, false)))
        };
        let result = listen(&board, events, || None, question).await.unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(board.lost(), None);
    }

    #[tokio::test]
    async fn an_announcement_that_was_missed_counts_from_when_others_took_its_place() {
        for is_answered_since in [false, true] {
            let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
            let (stack, events) = broadcast::channel(2);
            let question = async {
                stack.send(announced(&board, 7, false)).unwrap();
                for _ in 0..4 {
                    stack.send(announced(&board, 8, true)).unwrap();
                }
                yield_now().await;
                // Nobody knows yet what was missed.
                assert_eq!(board.lost(), None);
                if is_answered_since {
                    assert!(board.answered(answer(&board), &[]));
                }
                yield_now().await;
                Found::Ok(found(announced(&board, 7, false)))
            };
            listen(&board, events, || None, question).await.unwrap();
            let expected = if is_answered_since { None } else { REPLACED };
            assert_eq!(board.lost(), expected);
        }
    }

    #[tokio::test]
    async fn an_announcement_that_comes_with_the_end_of_a_scan_is_not_missed() {
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let (stack, events) = broadcast::channel(2);
        let question = async {
            stack.send(announced(&board, 7, false)).unwrap();
            Found::Ok(found(announced(&board, 7, false)))
        };
        listen(&board, events, || None, question).await.unwrap();
        assert_eq!(board.lost(), REPLACED);
    }

    #[tokio::test]
    async fn a_flood_of_announcements_does_not_keep_a_scan_from_its_end() {
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let (stack, events) = broadcast::channel(4);
        // Each announcement that is heard brings the next.
        let heard = AtomicUsize::new(0);
        let flood = || {
            let count = heard.fetch_add(1, Ordering::Relaxed);
            assert!(count < 10_000, "the scan does not end");
            stack.send(announced(&board, 7, false)).unwrap();
            None
        };
        flood();
        // What ends a scan is a timer, which takes its part of what a task may do at a time.
        let (ends, end) = oneshot::channel();
        ends.send(found(announced(&board, 7, false))).unwrap();
        let question = async { Found::Ok(end.await.unwrap()) };
        let result = listen(&board, events, flood, question).await;
        assert_eq!(result.unwrap().len(), 1);
        assert_eq!(board.lost(), REPLACED);
    }

    #[tokio::test]
    async fn a_scan_that_fails_still_tells_of_what_it_heard() {
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let (stack, events) = broadcast::channel(2);
        let question = async {
            stack.send(announced(&board, 7, false)).unwrap();
            Found::Err(CallError::TookTooLong)
        };
        let result = listen(&board, events, || None, question).await;
        assert_eq!(result.unwrap_err(), CallError::TookTooLong);
        assert_eq!(board.lost(), REPLACED);
    }

    #[tokio::test]
    async fn the_number_of_the_local_network_does_not_hide_another_device() {
        for (own, expected) in [(Some(5), REPLACED), (Some(6), None), (None, None)] {
            let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
            let (stack, events) = broadcast::channel(2);
            let mut event = announced(&board, 7, true);
            event.device.source_network = Some(5);
            event.device.source_address = Some(board.settings.address.mac().into());
            let question = async {
                stack.send(event).unwrap();
                yield_now().await;
                Found::Ok(Vec::new())
            };
            listen(&board, events, || own, question).await.unwrap();
            assert_eq!(board.lost(), expected, "{own:?}");
        }
    }

    #[tokio::test]
    async fn a_row_that_the_stack_forgets_is_no_announcement() {
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let (stack, events) = broadcast::channel(2);
        let question = async {
            let mut event = announced(&board, 7, false);
            event.kind = DeviceEventKind::Lost;
            stack.send(event).unwrap();
            yield_now().await;
            drop(stack);
            yield_now().await;
            Found::Ok(Vec::new())
        };
        listen(&board, events, || None, question).await.unwrap();
        assert_eq!(board.lost(), None);
    }
}
