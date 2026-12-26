//! Asks the devices over the wire whether they still answer, as any reader would.
//!
//! A device can die without a word: its socket fails, or a task of the stack ends. Nothing in this process tells of
//! that, so somebody has to ask.

use std::net::Ipv4Addr;
use std::time::Duration;

use bacnet_client::client::{BACnetClient, ClientConfig, ClientOptions, RequestSettings};
use bacnet_transport::bip::BipTransport;
use bacnet_types::enums::{ObjectType, PropertyIdentifier};
use bacnet_types::error::Error;
use bacnet_types::primitives::ObjectIdentifier;
use tokio::time::{MissedTickBehavior, interval};

use crate::link::{Quiet, on_a_free_port};
use crate::list::Place;

/// How often a device is asked again when no answer comes.
const ASKED_AGAIN: u8 = 2;

/// Starts a client at `address`, which waits for `answer_within` each time that it asks.
///
/// # Errors
///
/// No link starts there.
pub async fn client_at(
    address: Ipv4Addr,
    answer_within: Duration,
    options: ClientOptions,
) -> Result<BACnetClient<Quiet<BipTransport>>, Error> {
    let config = ClientConfig {
        requests: RequestSettings::new()
            .with_apdu_timeout(answer_within)
            .with_apdu_retries(ASKED_AGAIN),
        ..ClientConfig::default()
    };
    let start =
        async |link| BACnetClient::start_with_options(config.clone(), link, options.clone()).await;
    on_a_free_port(address, start).await
}

/// A BACnet client at the devices' own address.
pub struct Asker(BACnetClient<Quiet<BipTransport>>);

impl Asker {
    /// Starts the client. It waits for `answer_within` each time that it asks.
    ///
    /// # Errors
    ///
    /// No link starts at `address`.
    pub async fn start(address: Ipv4Addr, answer_within: Duration) -> Result<Self, Error> {
        let client = client_at(address, answer_within, ClientOptions::default());
        client.await.map(Self)
    }

    /// Asks the device at `place` for its name. Another device there does not know the instance number.
    async fn ask(&self, place: Place) -> Result<(), String> {
        let device = ObjectIdentifier::new(ObjectType::DEVICE, place.instance);
        let device = device.map_err(|error| place.failed(error))?;
        let (mac, name) = (place.mac(), PropertyIdentifier::OBJECT_NAME);
        let answered = self.0.read_property(&mac[..], device, name, None).await;
        let answered = answered.map(drop);
        answered.map_err(|error| place.failed(format!("does not answer: {error}")))
    }

    /// Asks each device once.
    ///
    /// # Errors
    ///
    /// The first device that does not answer.
    pub async fn ask_each(&self, places: &[Place]) -> Result<(), String> {
        for place in places {
            self.ask(*place).await?;
        }
        Ok(())
    }

    /// Asks one device after the other, each of them once in `within`, until one does not answer.
    pub async fn ask_in_turn(&self, places: &[Place], within: Duration) -> String {
        let mut next = interval(within / places.len().max(1) as u32);
        next.set_missed_tick_behavior(MissedTickBehavior::Delay);
        for place in places.iter().cycle() {
            next.tick().await;
            if let Err(why) = self.ask(*place).await {
                return why;
            }
        }
        "there is no device to ask".to_owned()
    }
}
