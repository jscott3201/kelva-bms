//! Many claims on one device: which comes first, and what goes on beside them.

use std::ops::RangeInclusive;
use std::time::Duration;

use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_drivers::contract::DeviceState;
use kelva_points::command::{
    AskedEnd, ClaimState, CommandSettings, EndCause, Outcome, WriteRequest,
};
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::Value;
use tokio::task::JoinHandle;
use tokio::time::sleep;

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

    /// The selector with the id `number` gives no answer from here on. Everything else on the device does.
    fn silence(&self, number: u8) {
        let object = self.objects[usize::from(number) - 1];
        self.site.device.ignore(object);
    }

    /// Chooses the state 3 for the selector with the id `number`, until `end`.
    pub async fn choose(&self, node: &Node, number: u8, end: AskedEnd) {
        let request = choice(number, &format!("select-{number}"), end);
        let claim = self.site.claim(node, request).await;
        assert_eq!(claim.outcome, Outcome::Applied);
    }
}

/// Asks for the state 3 of the selector with the id `number`.
fn choice(number: u8, key: &str, end: AskedEnd) -> WriteRequest {
    WriteRequest {
        point: id(number),
        value: Value::Multistate(3),
        unit: None,
        end,
        ..set(key, 0.0)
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

/// How often the node has tried to release the claim on the point with the id `number`.
fn tries(node: &Node, number: u8) -> u32 {
    let claims = node.commands.open_claims().into_iter();
    let claim = claims.into_iter().find(|claim| claim.point == id(number));
    claim.map_or(0, |claim| claim.release_tries)
}

/// The longest that one read or one release of a silent object takes.
const ONE_CALL: Duration = Duration::from_secs(7);

#[tokio::test(start_paused = true)]
async fn a_release_that_is_repeated_all_the_time_keeps_no_claim_in_doubt_from_being_read() {
    let selectors = Selectors::new(5).await;
    let (site, node) = (&selectors.site, selectors.start_node().await);
    for number in 2..=5 {
        let end = AskedEnd::After(60 * MINUTE);
        selectors.choose(&node, number, end).await;
    }
    let claims = node.commands.open_claims().into_iter();
    let silent = claims.into_iter().find(|claim| claim.point == id(2));
    let silent = silent.unwrap().id;
    selectors.silence(2);
    site.finish(node.release(silent)).await.unwrap();

    node.device_was_lost();
    site.pass(SECOND).await;
    assert_eq!(unconfirmed(&node), 3);
    let before = tries(&node, 2);
    for _ in 0..120 {
        let more = tries(&node, 2) - before;
        let read = 3 - u32::try_from(unconfirmed(&node)).unwrap();
        // One read for each try, after the one that had its turn when the device was lost.
        assert!(more <= 1 + read, "{more} tries and {read} reads");
        if read == 3 {
            break;
        }
        drop(node.release(silent));
        site.pass(SECOND / 2).await;
    }
    assert_eq!(unconfirmed(&node), 0);
    // The tries go on as well.
    let more = tries(&node, 2) - before;
    assert!(more >= 2, "{more}");
}

#[tokio::test(start_paused = true)]
async fn an_end_gets_its_tries_however_many_claims_in_doubt_are_to_be_read() {
    // Each read of a silent object takes so long that there is always another one due.
    let selectors = Selectors::new(22).await;
    let (site, node) = (&selectors.site, selectors.start_node().await);
    for number in 2..=22 {
        let length = if number == 22 {
            5 * MINUTE
        } else {
            60 * MINUTE
        };
        let end = AskedEnd::After(length);
        selectors.choose(&node, number, end).await;
    }
    let claims = node.commands.open_claims().into_iter();
    let ends = claims.into_iter().find(|claim| claim.point == id(22));
    let ends = ends.unwrap().hold.unwrap().ends;
    (2..=22).for_each(|number| selectors.silence(number));
    node.device_was_lost();
    site.pass(ends.checked_duration_since(site.now()).unwrap())
        .await;
    assert_eq!(unconfirmed(&node), 21);

    let mut last = site.now();
    for count in 1..=5_u32 {
        site.pass_until(SECOND / 10, || tries(&node, 22) >= count)
            .await;
        // One read, the try itself, and the wait after the one before, which is 1, 2, 4 and 8 s.
        let took = site.now().checked_duration_since(last).unwrap();
        assert!(took <= 2 * ONE_CALL + 2 * SECOND, "{count}: {took:?}");
        last = site.now();
    }
    assert_eq!(unconfirmed(&node), 20);
}

/// After a loss every slot is looked at at once, because the device may answer now for what it did not before.
#[tokio::test(start_paused = true)]
async fn however_often_the_device_is_lost_each_of_the_claims_that_end_gets_its_tries() {
    let selectors = Selectors::new(6).await;
    let (site, node) = (&selectors.site, selectors.start_node().await);
    for number in 2..=6 {
        let end = AskedEnd::After(MINUTE);
        selectors.choose(&node, number, end).await;
        selectors.silence(number);
    }
    for _ in 0..12 {
        site.pass(10 * SECOND).await;
        node.device_was_lost();
    }
    let tried: Vec<_> = (2..=6).map(|number| tries(&node, number)).collect();
    assert!(tried.iter().all(|tries| *tries > 0), "{tried:?}");
    let (most, least) = (tried.iter().max(), tried.iter().min());
    assert!(most.unwrap() - least.unwrap() <= 1, "{tried:?}");
}

/// Each of them writes to one of the points `numbers`, waits for a while and releases that, all the time.
fn people(node: &Node, numbers: RangeInclusive<u8>, wait: Duration) -> Vec<JoinHandle<()>> {
    let people = numbers.map(|number| {
        let (commands, releaser) = (node.commands.clone(), node.releaser.clone());
        tokio::spawn(async move {
            for count in 0_u32.. {
                let request = choice(number, &format!("{number}-{count}"), AskedEnd::Default);
                let written = commands.write(request).await;
                assert_eq!(written.outcome, Outcome::Applied);
                sleep(wait).await;
                releaser.release(written.claim.unwrap().id).await.unwrap();
            }
        })
    });
    people.collect()
}

fn they_stop(people: Vec<JoinHandle<()>>) {
    for person in people {
        assert!(!person.is_finished());
        person.abort();
    }
}

/// With two of them a write waits behind each new release.
#[tokio::test(start_paused = true)]
async fn two_people_who_write_and_release_all_the_time_keep_no_other_claim_from_its_tries() {
    let selectors = Selectors::new(13).await;
    let (site, node) = (&selectors.site, selectors.start_node().await);
    for number in 2..=11 {
        let length = if number == 11 { MINUTE } else { 60 * MINUTE };
        let end = AskedEnd::After(length);
        selectors.choose(&node, number, end).await;
    }
    selectors.silence(11);
    let people = people(&node, 12..=13, Duration::ZERO);
    // There is always a claim in doubt as well.
    for _ in 0..120 {
        node.device_was_lost();
        site.pass(SECOND).await;
    }
    they_stop(people);
    let (_, released) = site.sent();
    assert!(released > 40, "{released}");
    assert!(tries(&node, 11) >= 6, "{}", tries(&node, 11));
}

/// With three of them, and these times, a new release comes during each write. Nothing else had its turn when the
/// first try for a release had none, and came before all others.
#[tokio::test(start_paused = true)]
async fn three_people_who_write_and_release_all_the_time_keep_no_other_claim_from_its_end() {
    for (answer, wait) in [
        (50, 450),
        (50, 650),
        (100, 700),
        (200, 1200),
        (400, 2200),
        (600, 3200),
    ] {
        let (answer, wait) = (Duration::from_millis(answer), Duration::from_millis(wait));
        let selectors = Selectors::new(10).await;
        let (site, node) = (&selectors.site, selectors.start_node().await);
        for (number, minutes) in [(2, 60), (3, 1), (4, 1)] {
            let end = AskedEnd::After(minutes * MINUTE);
            selectors.choose(&node, number, end).await;
        }
        site.device.answer_after(answer);
        let people = people(&node, 8..=10, wait);
        site.pass(20 * SECOND).await;
        node.device_was_lost();
        let of = |number| {
            let claims = node.commands.open_claims().into_iter();
            claims.into_iter().find(|claim| claim.point == id(number))
        };
        let ends = of(4).unwrap().hold.unwrap().ends;
        site.pass(ends.checked_duration_since(site.now()).unwrap())
            .await;
        assert_eq!(of(2).unwrap().state, ClaimState::Applied);

        // Time for a few calls and as many writes.
        site.pass(3 * SECOND + 40 * answer).await;
        assert_eq!((of(3), of(4)), (None, None), "{answer:?}, {wait:?}");
        they_stop(people);
    }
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
