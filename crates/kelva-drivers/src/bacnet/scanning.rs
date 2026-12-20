//! The question who is there, and what is heard while it waits for answers.

use std::pin::pin;

use bacnet_client::client::{DeviceEvent, DeviceEventKind};
use bacnet_ops::device::Discovered;
use bacnet_ops::{DeviceAddress, Discover, OpsError};
use bacnet_transport::port::TransportPort;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

use super::board::{Board, Call};
use super::connection::Connection;

/// Asks `question` as a part of `call`. The board hears of another device at the configured address as
/// [`listen`] tells.
pub(super) async fn discover<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    call: &Call<'_>,
    question: Discover,
) -> Result<Vec<Discovered>, OpsError> {
    let client = &connection.client;
    let events = client.device_events();
    let own_network = || client.low_level().network_number();
    let question = call.charge(client.discover(question));
    listen(board, events, own_network, question).await
}

/// Waits for the result of `question`, and tells the board of another device at the configured address
/// as soon as one of `events` is of it. It does not wait for the result with that: by then the configured
/// device may have answered a regular read, which is newer.
///
/// `own_network` gives the number of the local network, if it is known.
async fn listen(
    board: &Board,
    mut events: Receiver<DeviceEvent>,
    own_network: impl Fn() -> Option<u16>,
    question: impl Future<Output = Result<Vec<Discovered>, OpsError>>,
) -> Result<Vec<Discovered>, OpsError> {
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
            event = events.recv() => event,
            found = &mut question => break found?,
        };
        match event {
            Ok(event) => hear(&event),
            Err(RecvError::Lagged(_)) => missed = Some(board.mark()),
            Err(RecvError::Closed) => break question.await?,
        }
    };
    if !events.is_empty() {
        missed = Some(board.mark());
    }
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

    use std::time::UNIX_EPOCH;

    use bacnet_client::discovery::DiscoveredDevice;
    use bacnet_types::enums::{ObjectType, Segmentation};
    use bacnet_types::primitives::ObjectIdentifier;
    use kelva_base::clock::SimulatedClock;
    use tokio::sync::broadcast;
    use tokio::task::yield_now;

    use super::*;
    use crate::bacnet::board::tests::{answer, board};
    use crate::contract::DownReason;

    const REPLACED: Option<DownReason> = Some(DownReason::Replaced);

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
            Ok(found(announced(&board, 7, false)))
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
                Ok(found(announced(&board, 7, false)))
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
            Ok(found(announced(&board, 7, false)))
        };
        listen(&board, events, || None, question).await.unwrap();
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
                Ok(Vec::new())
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
            Ok(Vec::new())
        };
        listen(&board, events, || None, question).await.unwrap();
        assert_eq!(board.lost(), None);
    }
}
