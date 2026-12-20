//! Many claims on one device: which comes first, and what goes on beside them.

use std::time::Duration;

use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_drivers::contract::DeviceState;
use kelva_points::command::{
    AskedEnd, ClaimState, CommandSettings, EndCause, Outcome, WriteRequest,
};
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::Value;

use crate::support::{
    MINUTE, Node, SECOND, SETPOINT, Site, boot, end_of, id, set, setpoint, settings,
};

/// A device with the setpoint and some mode selectors.
pub struct Selectors {
    pub site: Site,
    objects: Vec<ObjectIdentifier>,
}

impl Selectors {
    /// As many points as `count`, with the ids from 1 on. The first is the setpoint.
    pub async fn new(count: u8) -> Self {
        let site = Site::new().await;
        let mut objects = vec![SETPOINT.object()];
        for number in 2..=count {
            let selector = site.device.add_mode_selector(number.into()).await;
            objects.push(selector.unwrap());
        }
        Self { site, objects }
    }

    /// Starts a node that may write all of them.
    pub async fn start_node(&self) -> Node {
        let selectors = (2..).zip(&self.objects[1..]).map(|(number, _)| Point {
            id: id(number),
            accepts: Accepts::Multistate { range: Some(1..=4) },
            ..setpoint()
        });
        let settings = CommandSettings {
            allowed: std::iter::once(setpoint()).chain(selectors).collect(),
            ..settings(boot("first", false))
        };
        let node = self.site.start_node_for(settings, &self.objects).await;
        node.unwrap()
    }

    /// Chooses the state 3 for the selector with the id `number`, until `end`.
    pub async fn choose(&self, node: &Node, number: u8, end: AskedEnd) {
        let choose = WriteRequest {
            point: id(number),
            value: Value::Multistate(3),
            unit: None,
            end,
            ..set(&format!("select-{number}"), 0.0)
        };
        let claim = self.site.claim(node, choose).await;
        assert_eq!(claim.outcome, Outcome::Applied);
    }
}

fn unconfirmed(node: &Node) -> usize {
    let claims = node.commands.open_claims().into_iter();
    let unconfirmed = claims.filter(|claim| claim.state == ClaimState::Unconfirmed);
    unconfirmed.count()
}

#[tokio::test(start_paused = true)]
async fn claims_that_end_together_are_all_released_while_the_device_is_read_and_people_write() {
    let selectors = Selectors::new(40).await;
    let (site, node) = (&selectors.site, selectors.start_node().await);
    let end = site.date() + 5 * MINUTE;
    for number in 2..=40 {
        selectors.choose(&node, number, AskedEnd::At(end)).await;
    }
    site.device.answer_after(SECOND / 2);
    let left = end.duration_since(site.date()).unwrap();
    site.pass(left - SECOND).await;
    assert_eq!(node.commands.open_claims().len(), 39);
    assert_eq!(site.sent(), (39, 0));

    // Each release is four requests, so all of them take more than a minute.
    let mut longest = Duration::ZERO;
    let mut answer = None;
    for step in 0..2_400_u32 {
        site.pass(SECOND / 20).await;
        let health = node.read.health();
        let device = &health.devices[0];
        assert_eq!(device.state, DeviceState::Online);
        let last = device.last_answer.unwrap().monotonic();
        longest = longest.max(site.now().checked_duration_since(last).unwrap());
        if step == 400 {
            let still = node.commands.open_claims().len();
            assert!((20..39).contains(&still), "{still}");
            let write = tokio::spawn(node.commands.write(set("now", 21.0)));
            answer = Some((site.now(), write));
        }
        if let Some((asked, _)) = answer.take_if(|(_, answer)| answer.is_finished()) {
            // One release, one regular read, and its own three requests.
            let took = site.now().checked_duration_since(asked).unwrap();
            assert!(took < 6 * SECOND, "{took:?}");
        }
    }
    assert!(answer.is_none());
    // The poll interval, one release and the read itself.
    assert!(longest < 9 * SECOND, "{longest:?}");
    let [claim] = &node.commands.open_claims()[..] else {
        panic!("{:?}", node.commands.open_claims());
    };
    assert_eq!(claim.point, id(1));
    assert_eq!(site.sent(), (40, 39));
    let over = |row: &&[String; 4]| row[1] == "over" && row[3] == "expired";
    assert_eq!(site.rows().iter().filter(over).count(), 39);
}

#[tokio::test(start_paused = true)]
async fn what_is_to_end_comes_before_what_is_only_looked_at() {
    let selectors = Selectors::new(12).await;
    let (site, node) = (&selectors.site, selectors.start_node().await);
    for number in 2..=12 {
        let length = if number == 12 { MINUTE } else { 60 * MINUTE };
        selectors
            .choose(&node, number, AskedEnd::After(length))
            .await;
    }
    // It ends while the node has no power, and all of them are due when that is back.
    node.crash(site).await;
    site.pass(2 * MINUTE).await;
    site.device.answer_after(SECOND / 2);
    let node = selectors.start_node().await;
    site.pass_until(SECOND / 10, || site.sent().1 > 0).await;
    assert_eq!(unconfirmed(&node), 10);
    site.pass(20 * SECOND).await;
    assert_eq!(unconfirmed(&node), 0);
    assert_eq!(node.commands.open_claims().len(), 10);
}

/// A write reads the slot of its own point before it writes. The others wait for their turn.
#[tokio::test(start_paused = true)]
async fn after_a_loss_a_person_does_not_wait_until_every_other_claim_was_read() {
    let selectors = Selectors::new(40).await;
    let (site, node) = (&selectors.site, selectors.start_node().await);
    for number in 2..=40 {
        selectors.choose(&node, number, AskedEnd::Default).await;
    }
    site.device.answer_after(SECOND / 2);
    node.device_was_lost();
    site.pass(SECOND).await;
    let asked = site.now();
    let write = tokio::spawn(node.commands.write(set("now", 21.0)));
    // The last one that would be read.
    let claims = node.commands.open_claims().into_iter();
    let last = claims.max_by_key(|claim| claim.point).unwrap();
    let release = tokio::spawn(node.commands.release(end_of(last.id)));
    let write = site.finish(write).await.unwrap();
    assert_eq!(write.outcome, Outcome::Applied);
    let released = site.finish(release).await.unwrap().unwrap();
    assert_eq!(released.state, ClaimState::Over(EndCause::Released));
    let took = site.now().checked_duration_since(asked).unwrap();
    // A read that was under way, one of the driver, three requests for the write and four for the release, and
    // one more that is due between the two.
    assert!(took < 8 * SECOND, "{took:?}");
    assert!(unconfirmed(&node) > 20, "{}", unconfirmed(&node));
    site.pass(60 * SECOND).await;
    assert_eq!(unconfirmed(&node), 0);
}

#[tokio::test(start_paused = true)]
async fn a_loss_that_is_over_before_the_next_look_is_noticed_all_the_same() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    // The device started anew and has forgotten the value, and it answers again already.
    site.foreign_write(SETPOINT, 8, PropertyValue::Null).await;
    node.device_was_lost();
    site.pass(2 * SECOND).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Lost));
}
