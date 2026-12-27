//! What the story of the core does to the building and its node, beside what a story of a fan needs: a clock that is set
//! back, a node that is killed, a person's commands, and frames that nobody records.
//!
//! How many frames run while a test waits for the threads of the node is a matter of the machine. Where that counts, the test
//! [holds the frames](Building::hold_the_frames) and lets them run one by one. What waits for a time of its own, such as a
//! writer that leaves a busy store alone for a second, does not go on while the clock stands.

use std::thread;
use std::time::{Duration, Instant};

use bacnet_encoding::apdu::{Apdu, decode_apdu};
use bacnet_encoding::npdu::decode_npdu;
use bacnet_types::enums::ConfirmedServiceChoice;
use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::MonotonicTime;
use kelva_base::supervision::faults::{Fault, put_into};
use kelva_bench_device::{ACTIVE, Point as Simulated};
use kelva_kernel_clock::KernelClock;
use kelva_node::node::Part;
use serde_json::{Value as Json, json};
use tokio::time::sleep;

use super::{Building, STEP, ask, fan, lock, status};

/// How long anything may take in real time that the test waits for. The longest is an entry that the node holds back for a
/// minute after the last one of its kind. That takes ten seconds, and has taken over thirty on a machine that had far too
/// much to do.
const LONG: Duration = Duration::from_secs(60);

/// How long before a frame the clock stands when a test holds the frames.
pub(super) const BEFORE_A_FRAME: Duration = Duration::from_millis(500);

fn kernel_clock(is_synchronised: bool) -> KernelClock {
    KernelClock {
        is_synchronised,
        max_error: Duration::from_millis(5),
    }
}

/// Asks `look` in real time until it gives something.
fn in_real_time<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + LONG;
    loop {
        if let Some(seen) = look() {
            return seen;
        }
        assert!(Instant::now() < end, "not within {LONG:?}: {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

/// Waits until a thread of the node has done everything that there was to do for it when this was called: the scan thread
/// has run a frame that was due, or the loader has made an engine. The clock stands meanwhile.
///
/// Such a thread does a piece of work between two marks of its heartbeat, and nobody else says when. So each mark is seen by
/// a fault that is let go at once. The first one comes after the call, and at the second one the work is done.
pub(super) fn until_it_has_come_round(part: Part) {
    for _ in 0..2 {
        let passes = put_into(part.code(), Fault::Block);
        in_real_time(part.name(), || passes.is_taken().then_some(()));
    }
}

impl Building {
    /// From now on the kernel says that its clock is synchronised, and that it is right to a few milliseconds.
    pub fn is_synchronised(&self) {
        *lock(&self.kernel) = Some(kernel_clock(true));
    }

    /// Sets the time of day back. The boot clock goes on as before, and the frames of the rule by it. From now on the kernel
    /// says whether its clock is synchronised: it is not when a person has set it.
    ///
    /// Whoever asks the kernel waits until both have happened, so no look of the node comes between them.
    pub fn is_set_back(&self, by: Duration, is_synchronised: bool) {
        let mut kernel = lock(&self.kernel);
        let mut pace = lock(&self.pace);
        let civil = self.clock.clock().now().civil();
        self.clock.set_civil(civil - by);
        pace.next_frame -= by;
        *kernel = Some(kernel_clock(is_synchronised));
    }

    /// Lets time pass until `look` gives something. How many frames that takes is a matter of the machine, so go on from
    /// [the next frame](Self::until_the_next_frame) when it matters how far the next one is.
    pub async fn until<T>(&self, what: &str, mut look: impl AsyncFnMut() -> Option<T>) -> T {
        let end = Instant::now() + LONG;
        loop {
            self.clock_is_kept();
            if let Some(seen) = look().await {
                return seen;
            }
            assert!(Instant::now() < end, "not within {LONG:?}: {what}");
            // It is the threads that take their time.
            thread::sleep(Duration::from_millis(1));
            sleep(STEP).await;
        }
    }

    /// Lets time pass until the node has run its next frame.
    pub async fn until_the_next_frame(&self) {
        let last = self.last_frame();
        let has_run = async || (self.last_frame() > last).then_some(());
        self.until("the next frame", has_run).await;
    }

    /// From now on the clock stands a moment before a frame is due, until the test [lets it run](Self::run_a_frame) or
    /// [all of them](Self::let_the_frames_run). This waits until it stands. Everything else goes on: the runtime with its
    /// timers, and the threads.
    pub async fn hold_the_frames(&self) {
        self.stands_after(0).await;
    }

    /// Lets one frame run, and waits until the clock stands before the next.
    pub async fn run_a_frame(&self) {
        self.stands_after(1).await;
    }

    async fn stands_after(&self, frames: u64) {
        lock(&self.pace).may_run = Some(frames);
        let stands = async || {
            let pace = lock(&self.pace);
            let left = pace
                .next_frame
                .duration_since(self.clock.clock().now().civil());
            (pace.may_run == Some(0) && left.unwrap() <= BEFORE_A_FRAME).then_some(())
        };
        self.until("the time before a frame", stands).await;
    }

    /// Lets time pass until the node has read these values at the device: whether the fan is commanded, and whether it proves.
    ///
    /// The driver asks the device by Tokio's clock, and that goes on while the test holds the frames. So nobody can say how long
    /// before a frame the device is asked, and what the device does right after one frame can come too late for the next.
    pub async fn until_the_node_reads(&self, is_commanded: bool, proves: bool) {
        let wanted = [(fan(), is_commanded), (status(), proves)];
        let has_read = async || {
            for (point, value) in wanted {
                let (code, point) = self.get(&format!("/api/v0/points/{point}")).await;
                assert_eq!(code, 200, "{point}");
                let state = &point["state"];
                if state["quality"] != "ok" || state["value"]["boolean"] != value {
                    return None;
                }
            }
            Some(())
        };
        self.until("the values of the device", has_read).await;
    }

    /// The clock goes on by itself again.
    pub fn let_the_frames_run(&self) {
        lock(&self.pace).may_run = None;
    }

    /// The instant of the last frame by the boot clock, which nobody can set.
    pub fn last_frame(&self) -> MonotonicTime {
        let pace = lock(&self.pace);
        let now = self.clock.clock().now();
        let left = pace.next_frame.duration_since(now.civil()).unwrap();
        let next = now.monotonic().since_origin() + left;
        MonotonicTime::from_origin(next - pace.period)
    }

    /// How many frames the node that runs has run.
    pub fn frames(&self) -> u64 {
        lock(&self.pace).frames
    }

    /// Waits until the loader has made the engine of the rule, which it does in real time. So the next frame finds it.
    pub fn until_the_engine_is_made(&self) {
        until_it_has_come_round(Part::Loader);
    }

    /// Whether somebody records the frames. While the test has made the recorder fail nobody does.
    pub fn frames_are_recorded(&self, is_so: bool) {
        lock(&self.pace).is_unrecorded = !is_so;
    }

    /// Kills the node that runs, as far as that can be done to a part of this process: nothing of it is stopped in order. The
    /// locks of its store go with it, so the next one can start at once. The clock stands until then.
    pub fn kill(&mut self) {
        self.clock_is_kept();
        self.running.take().expect("a node runs");
        drop(lock(&self.pace).node.take());
    }

    /// Whether the slot of the node on the fan holds it on.
    pub async fn fan_is_held_on(&self) -> bool {
        self.slot_on_the_fan().await == ACTIVE
    }

    /// Whether that slot is empty: no value at all, not even off, which would hold the fan as well.
    pub async fn fans_slot_is_empty(&self) -> bool {
        self.slot_on_the_fan().await == PropertyValue::Null
    }

    async fn slot_on_the_fan(&self) -> PropertyValue {
        let slots = self.device.priority_array(Simulated::SupplyFanCommand);
        slots.await.unwrap()[7].clone()
    }

    /// How many requests of the nodes were not for a value of the device but to change something there: a slot that was
    /// written or emptied, or anything else.
    pub fn writes(&self) -> usize {
        let reads = [
            ConfirmedServiceChoice::READ_PROPERTY,
            ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE,
        ];
        let frames = self.link.sent_by_node().into_iter();
        let writes = frames.filter(|frame| {
            let npdu = decode_npdu(frame.clone()).unwrap();
            let apdu = (!npdu.is_network_message()).then(|| decode_apdu(npdu.payload).unwrap());
            matches!(apdu, Some(Apdu::ConfirmedRequest(request)) if !reads.contains(&request.service_choice))
        });
        writes.count()
    }

    /// Has a person command the fan on, until somebody releases it. Gives the answer of the API.
    ///
    /// On a slow disk the node has two answers for which it sent nothing and says to ask again with the same key, and this
    /// does so: `storage_not_known`, when the disk did not say in time whether it has the claim, and `storage_failed`, when
    /// the store was busy with other changes for too long. Both ask for a wait of one second. A `storage_failed` that asks for
    /// a minute is of a disk that has failed. That and every other refusal is the answer, whatever it says of the key.
    pub async fn command_the_fan(&self, key: &str) -> (u16, Json) {
        let body = json!({
            "value": {"kind": "boolean", "boolean": true},
            "level": "operator", "by": "Ada", "reason": "Filter change", "ends": null,
        });
        let head = format!(
            "POST /api/v0/points/{}/commands HTTP/1.1\r\nIdempotency-Key: {key}",
            fan()
        );
        let is_answered = async || {
            let (status, answer) = self.post(&head, &body).await;
            let is_of_the_disk = ["storage_not_known", "storage_failed"]
                .iter()
                .any(|code| answer["code"] == *code);
            let is_to_ask_again = status == 503
                && is_of_the_disk
                && answer["retry_after_s"] == 1
                && answer["ask_again_with"] == "same_key";
            (!is_to_ask_again).then_some((status, answer))
        };
        self.until("an answer to the command", is_answered).await
    }

    /// Has a person command the fan on, and waits until the device has it. Gives the id of the claim.
    pub async fn turn_on_the_fan(&self, key: &str) -> String {
        let (status, claim) = self.command_the_fan(key).await;
        assert_eq!(status, 200, "{claim}");
        let claim = claim["id"].as_str().unwrap().to_owned();
        self.until_the_claim(&claim, "applied").await;
        assert!(self.fan_is_held_on().await);
        claim
    }

    /// Has a person release a claim, and waits until it is over.
    pub async fn release(&self, claim: &str) {
        let head = format!("POST /api/v0/claims/{claim}/release HTTP/1.1");
        let (status, answer) = self.post(&head, &json!({"by": "Ada"})).await;
        assert_eq!(status, 200, "{answer}");
        self.until_the_claim(claim, "over").await;
        assert!(self.fans_slot_is_empty().await);
    }

    /// Lets time pass until the API says this of the claim.
    pub async fn until_the_claim(&self, claim: &str, state: &str) {
        let is_so = async || {
            let (status, claim) = self.get(&format!("/api/v0/claims/{claim}")).await;
            assert_eq!(status, 200, "{claim}");
            (claim["state"]["is"] == state).then_some(())
        };
        self.until(&format!("a claim that is {state}"), is_so).await;
    }

    async fn post(&self, head: &str, body: &Json) -> (u16, Json) {
        let body = body.to_string();
        let length = body.len();
        let head = format!("{head}\r\nContent-Type: application/json\r\nContent-Length: {length}");
        ask(self.api(), &head, &body).await.unwrap()
    }

    /// Moves the device to where a file of [a site off loopback](super::Site::is_off_loopback) has it.
    pub fn move_off_loopback(&mut self) {
        self.site.is_off_loopback = true;
        self.link.move_device("192.0.2.2:47808".parse().unwrap());
    }
}
