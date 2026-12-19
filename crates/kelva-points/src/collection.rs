//! From a driver's stream into the latest-value table.
//!
//! A driver says what a device answered, in types of its own, and judges none of it. A [`Collector`]
//! turns that into what the table takes: a sample becomes an [`Observation`], and a device that is
//! silent becomes a down mark on each of its points. It is the only place that knows both sides.
//!
//! It converts no number. A value is kept in the unit in which the device gave it, and a device that
//! names another unit than the one its point declares gives a bad value and not a wrong one.
//!
//! A driver's stream holds at most one sample and one down mark for a point, the newest, so a
//! collector that falls behind loses the samples in between and never the last state. The driver
//! counts those. The collector counts what the table did not take, in [`Counts`].

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kelva_drivers::contract::{self, DeviceText, DeviceUnit, Down, Update, Updates};

use crate::point::{PointUnit, Unit};
use crate::sample::{DeviceFlags, Observation, Value, Via};
use crate::table::{Intake, LatestValues, NotTaken};
use crate::text::FieldText;

/// Takes what drivers report into the table.
#[derive(Debug)]
pub struct Collector {
    intake: Intake,
    latest: LatestValues,
    counts: Mutex<Counts>,
}

/// What became of the updates that a [`Collector`] got. The counts start with it and only grow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Samples that the table took, those without a usable value among them.
    pub samples: u64,
    /// Down marks that the table took.
    pub downs: u64,
    /// Updates from before what the table already knew of the point. A few are normal.
    pub outdated: u64,
    /// Updates of a point that is disabled. They are normal until its collection ends.
    pub disabled: u64,
    /// Updates of a point that the table does not have. Any is a mistake of whoever watches points.
    pub unknown: u64,
    /// Updates from later than now. Any means that the driver and the table run on different clocks,
    /// and that the points of that driver are not kept up to date.
    pub after_now: u64,
    /// Samples whose device gave a time of its own that was later than the sample's arrival: its
    /// clock is fast. They are taken like any other, since nothing is judged by a device's time.
    pub device_ahead: u64,
    /// The furthest that a device's time was ahead of the arrival.
    pub furthest_ahead: Duration,
}

impl Collector {
    /// A collector that fills the table of `intake`.
    #[must_use]
    pub fn new(intake: Intake) -> Self {
        Self {
            latest: intake.latest_values(),
            intake,
            counts: Mutex::default(),
        }
    }

    /// Takes everything from `updates` until the stream ends, which it does when its driver stops or
    /// none of its points is watched any longer. The driver marks its points down before it stops.
    ///
    /// One collector can run several streams at once. A call that is dropped loses nothing that the
    /// stream still holds.
    pub async fn run(&self, updates: &mut Updates) {
        while let Some(update) = updates.next().await {
            self.take(update);
        }
    }

    /// Takes one update. One that the table refuses is counted and changes nothing.
    pub fn take(&self, update: Update) {
        let point = update.point();
        let (taken, is_sample) = match update {
            Update::Sample(sample) => {
                self.note_device_time(&sample);
                let unit = self.latest.read(point).ok();
                let unit = unit.and_then(|reading| reading.point().unit());
                let observation = observation(sample, unit);
                (self.intake.take(point, observation), true)
            }
            Update::Down(Down { reason, at, .. }) => {
                let reason = FieldText::new(&reason.to_string());
                (self.intake.mark_down(point, reason, at), false)
            }
        };
        let mut counts = self.lock();
        let count = match taken {
            Ok(()) if is_sample => &mut counts.samples,
            Ok(()) => &mut counts.downs,
            Err(NotTaken::Outdated(_)) => &mut counts.outdated,
            Err(NotTaken::Disabled(_)) => &mut counts.disabled,
            Err(NotTaken::UnknownPoint(_)) => &mut counts.unknown,
            Err(NotTaken::AfterNow(_)) => &mut counts.after_now,
        };
        *count += 1;
    }

    /// What became of the updates so far.
    #[must_use]
    pub fn counts(&self) -> Counts {
        *self.lock()
    }

    fn note_device_time(&self, sample: &contract::Sample) {
        let arrived = sample.arrived.civil();
        let ahead = sample
            .device_time
            .and_then(|time| time.duration_since(arrived).ok())
            .filter(|ahead| !ahead.is_zero());
        if let Some(ahead) = ahead {
            let mut counts = self.lock();
            counts.device_ahead += 1;
            counts.furthest_ahead = counts.furthest_ahead.max(ahead);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Counts> {
        // Numbers are whole after any panic.
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the table takes for `sample`, of a point whose values are in `unit`.
fn observation(sample: contract::Sample, unit: Option<PointUnit>) -> Observation {
    let value = match sample.value {
        Ok(value) => check_unit(&value, sample.unit, unit).and_then(|()| converted(value)),
        Err(problem) => Err(FieldText::new(&problem.to_string())),
    };
    Observation {
        value,
        flags: sample.flags.map(flags),
        via: via(sample.via),
        arrived: sample.arrived,
    }
}

/// Refuses a number in another unit than its point's. A device that names no unit, and a point that
/// declares none, leave nothing to compare.
fn check_unit(
    value: &contract::Value,
    given: Option<DeviceUnit>,
    declared: Option<PointUnit>,
) -> Result<(), FieldText> {
    let (contract::Value::Number(_), Some(given), Some(declared)) = (value, given, declared) else {
        return Ok(());
    };
    if is_same_unit(given, declared.unit) {
        return Ok(());
    }
    let reason = format!("the device gives the value in {given}, which is not the point's unit");
    Err(FieldText::new(&reason))
}

/// Whether a device means `unit` with the unit that it `given`. A unit that is not known here is
/// another one.
const fn is_same_unit(given: DeviceUnit, unit: Unit) -> bool {
    match (given, unit) {
        (DeviceUnit::Bacnet(number), Unit::DegreesCelsius) => number == 62,
        _ => false,
    }
}

fn converted(value: contract::Value) -> Result<Value, FieldText> {
    Ok(match value {
        contract::Value::Number(number) => Value::Number(number),
        contract::Value::Boolean(state) => Value::Boolean(state),
        contract::Value::Multistate(state) => Value::Multistate(state),
        contract::Value::Text(text) => Value::Text(cleaned(&text)?),
    })
}

/// The cleaned text. One that the driver had to cut is not taken for the whole one, even when what
/// is left of it fits.
fn cleaned(raw: &DeviceText) -> Result<FieldText, FieldText> {
    let text = FieldText::new(raw.uncleaned());
    if raw.is_cut() && !text.is_cut() {
        return Err(FieldText::new("the device's text is too long"));
    }
    Ok(text)
}

const fn flags(sent: contract::Flags) -> DeviceFlags {
    let contract::Flags {
        in_alarm,
        fault,
        overridden,
        out_of_service,
    } = sent;
    DeviceFlags {
        in_alarm,
        fault,
        overridden,
        out_of_service,
    }
}

const fn via(via: contract::Via) -> Via {
    match via {
        contract::Via::FirstRead => Via::FirstRead,
        contract::Via::Notification => Via::Notification,
        contract::Via::Poll => Via::Poll,
        contract::Via::CheckRead => Via::CheckRead,
    }
}
