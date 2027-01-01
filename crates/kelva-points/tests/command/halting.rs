//! The write half of the driver as a test gives it to the node: it can be held up, and it says what the node asks.

use std::collections::{BTreeMap, BTreeSet};
use std::future::pending;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::id::{ClaimId, DeviceId, PointId};
use kelva_base::supervision::Calls;
use kelva_drivers::contract::{
    DeviceIdentity, Levels, NotSent, Pending, ReleaseOrder, Report, StationAddress,
    Value as DeviceValue, WriteAnswer, WriteBlocked, WriteHalf, WriteOrder, WritePlace,
};

use crate::turns::{May, Turns};
use crate::wire::{INSTANCE, Told, Wire};

/// Where a node loses its power.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// The claim is in the ledger and the driver has the order, and nothing was sent.
    BeforeWrite,
    /// The device has the value, and its answer was read.
    AfterWrite,
    BeforeRelease,
    AfterRelease,
}

/// What the node was told of the slots right after the device had taken a write. The first read that succeeds says
/// what the device made of the value, if it was asked for in time and the device was not lost in between.
#[derive(Default)]
pub struct ReadBacks {
    pub told: Told,
    /// The writes of which nothing was read since: by place the claim, what was there before, and until when.
    waiting: BTreeMap<String, (String, Option<DeviceValue>, MonotonicTime)>,
    losses: BTreeMap<DeviceId, u64>,
}

impl ReadBacks {
    fn read(&mut self, place: &str, levels: &Levels) {
        if let Some((claim, before, until)) = self.waiting.remove(place) {
            let made = held_in(levels).filter(|made| Some(made) != before.as_ref());
            if levels.read.monotonic() < until {
                self.told.lock().unwrap().insert(claim, made);
            }
        }
    }
}

/// The value in the node's slot.
fn held_in(levels: &Levels) -> Option<DeviceValue> {
    levels.at(Some(8))?.as_ref().ok().cloned()
}

/// The driver's write half, which can be held up. It lets every order through as it is, or none.
pub struct Halting {
    pub device: Box<dyn WriteHalf>,
    pub halt: Arc<Mutex<Option<Halt>>>,
    /// Losses beside those that the driver counts.
    pub more_losses: Arc<AtomicU64>,
    pub clock: Clock,
    pub read_backs: Arc<Mutex<ReadBacks>>,
    pub wire: Arc<Wire>,
    /// The claims that somebody has asked to release.
    pub released: Arc<Mutex<BTreeSet<ClaimId>>>,
    pub turns: Turns,
}

impl Halting {
    fn asks_anew(&self, own: Option<ClaimId>) {
        self.wire.asks_anew(&self.released.lock().unwrap(), own);
    }

    /// A call for the slot at `place` begins that writes no value.
    fn begins(&self, place: &str, released: Option<ClaimId>) {
        // A claim whose device is not on loopback has no turn.
        let is_near = |place: &WritePlace| {
            let address = self.device.address_of(place.device);
            matches!(address, Some(StationAddress::Ip(at)) if at.ip().is_loopback())
        };
        let may = |place: &str| {
            let place = self.device.place_named(place).ok();
            let place =
                place.filter(|place| self.device.may_release(place).is_ok() && is_near(place));
            let may_write = |place: &WritePlace| self.device.may_write(place.device);
            let is_lost = |why| matches!(why, Err(WriteBlocked::DeviceLost(_)));
            May {
                release: place.is_some(),
                look: place.is_some_and(|place| !is_lost(may_write(&place))),
            }
        };
        let now = self.clock.now().monotonic();
        let wrong = self.turns.begins(place, released, now, may);
        self.wire.is_wrong(wrong);
    }

    /// What is read of a device that was away says nothing of the writes from before.
    fn is_away(&self, is_away: bool) {
        if is_away {
            self.read_backs.lock().unwrap().waiting.clear();
        }
    }

    fn around(
        &self,
        before: Halt,
        after: Halt,
        call: impl FnOnce() -> Pending<'static, Result<Report, NotSent>>,
    ) -> Pending<'static, Result<Report, NotSent>> {
        let halt = *self.halt.lock().unwrap();
        if halt == Some(before) {
            return Box::pin(pending());
        }
        let call = call();
        Box::pin(async move {
            let result = call.await;
            if halt == Some(after) {
                pending::<()>().await;
            }
            result
        })
    }
}

impl WriteHalf for Halting {
    fn may_write(&self, device: DeviceId) -> Result<(), WriteBlocked> {
        let may_write = self.device.may_write(device);
        self.is_away(may_write.is_err());
        self.turns.may_write(may_write.is_ok());
        may_write
    }

    fn may_release(&self, place: &WritePlace) -> Result<(), WriteBlocked> {
        let may_release = self.device.may_release(place);
        self.is_away(may_release.is_err());
        may_release
    }

    fn losses(&self, device: DeviceId) -> u64 {
        let losses = self.device.losses(device) + self.more_losses.load(Ordering::Relaxed);
        let before = (self.read_backs.lock().unwrap().losses).insert(device, losses);
        let is_lost = losses != before.unwrap_or_default();
        self.is_away(is_lost);
        if is_lost {
            self.turns.device_was_lost();
        }
        losses
    }

    fn in_flight(&self) -> Duration {
        self.device.in_flight()
    }

    fn calls(&self) -> Calls {
        self.device.calls()
    }

    fn place_of(&self, point: PointId) -> Result<WritePlace, NotSent> {
        let place = self.device.place_of(point)?;
        assert_eq!(place.identity, DeviceIdentity::Bacnet(INSTANCE));
        Ok(place)
    }

    fn place_named(&self, name: &str) -> Result<WritePlace, NotSent> {
        self.device.place_named(name)
    }

    fn address_of(&self, device: DeviceId) -> Option<StationAddress> {
        self.device.address_of(device)
    }

    fn as_sent(&self, point: PointId, value: &DeviceValue) -> Result<DeviceValue, NotSent> {
        self.turns.write_begins(point);
        self.device.as_sent(point, value)
    }

    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.asks_anew(Some(order.claim));
        self.turns.write_goes_out();
        let (claim, place) = (order.claim.to_string(), order.place.to_string());
        let call = self.around(Halt::BeforeWrite, Halt::AfterWrite, || {
            self.device.apply(order)
        });
        let (clock, until) = (self.clock.clone(), self.in_flight());
        let read_backs = Arc::clone(&self.read_backs);
        let turns = self.turns.clone();
        Box::pin(async move {
            let result = call.await;
            turns.ends(&place, clock.now().monotonic());
            if let Ok(report) = &result
                && report.answer == WriteAnswer::Accepted
            {
                let until = clock.now().monotonic().saturating_add(until);
                let write = (claim, held_in(&report.before), until);
                let mut read_backs = read_backs.lock().unwrap();
                read_backs.waiting.insert(place.clone(), write);
                if let Ok(levels) = &report.after {
                    read_backs.read(&place, levels);
                }
            }
            result
        })
    }

    fn release(&self, order: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.asks_anew(None);
        let place = order.place.to_string();
        self.begins(&place, Some(order.claim));
        let call = self.around(Halt::BeforeRelease, Halt::AfterRelease, || {
            self.device.release(order)
        });
        let read_backs = Arc::clone(&self.read_backs);
        let (turns, clock) = (self.turns.clone(), self.clock.clone());
        Box::pin(async move {
            let result = call.await;
            turns.ends(&place, clock.now().monotonic());
            let levels = match &result {
                Ok(report) => Some(&report.before),
                Err(why) => why.levels(),
            };
            if let Some(levels) = levels {
                read_backs.lock().unwrap().read(&place, levels);
            }
            result
        })
    }

    fn inspect(&self, place: WritePlace) -> Pending<'static, Result<Levels, NotSent>> {
        self.asks_anew(None);
        let name = place.to_string();
        self.begins(&name, None);
        let call = self.device.inspect(place);
        let read_backs = Arc::clone(&self.read_backs);
        let (turns, clock) = (self.turns.clone(), self.clock.clone());
        Box::pin(async move {
            let levels = call.await;
            turns.ends(&name, clock.now().monotonic());
            let levels = levels?;
            read_backs.lock().unwrap().read(&name, &levels);
            Ok(levels)
        })
    }
}
