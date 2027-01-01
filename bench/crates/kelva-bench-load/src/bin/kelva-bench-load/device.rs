//! One device: the BACnet server that serves its points, and what changes them.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bacnet_objects::accumulator::AccumulatorObject;
use bacnet_objects::analog::AnalogInputObject;
use bacnet_objects::binary::BinaryInputObject;
use bacnet_objects::device_identity::{DeviceIdentity, build_database_with_extra};
use bacnet_objects::multistate::MultiStateInputObject;
use bacnet_objects::traits::BACnetObject;
use bacnet_server::server::{BACnetServer, ServerConfig};
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::{ObjectType, PropertyIdentifier};
use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_load::mix::{Class, Mix, ObjectKind, Value};
use kelva_bench_load::plan::{Change, Plan};
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};

use crate::link::Quiet;

#[cfg(test)]
pub mod tests;

/// The instance number of the first device. The others follow it. It is none that `kelva-bench-device` has.
pub const FIRST_INSTANCE: u32 = 10_001;

/// The vendor id that the devices report. ASHRAE keeps it for itself, so no product has it.
const VENDOR_ID: u16 = 999;

/// A device that answers. Its points stand still until [`Self::change`].
pub struct Device<T: TransportPort + 'static> {
    server: BACnetServer<Quiet<T>>,
    mix: Mix,
    plan: Plan,
    counts: Arc<Counts>,
}

/// How many changes a device has begun and made so far, of all its points together. The first is counted before the
/// point has its value, and the second after it was read back and each subscriber was told.
///
/// So who looks at the changes made, asks the device for a value, and looks at the changes begun when the answer is there,
/// has a value that the plan had after one of those numbers or a number between them. That needs no time.
#[derive(Debug, Default)]
pub struct Counts {
    begun: AtomicU64,
    made: AtomicU64,
}

impl Counts {
    /// The changes that the device has begun.
    pub fn begun(&self) -> u64 {
        self.begun.load(Ordering::SeqCst)
    }

    /// The changes that the device has made.
    pub fn made(&self) -> u64 {
        self.made.load(Ordering::SeqCst)
    }
}

/// What a device did in a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// How many changes it made of each class of the mix.
    pub changes: Vec<u64>,
    /// When the last of them was due, from the beginning of the run.
    pub last: Duration,
    /// How long after its time the latest of them was made.
    pub latest: Duration,
}

impl<T: TransportPort + 'static> Device<T> {
    /// Starts the device `number`, counted from 0, on `link`.
    ///
    /// # Errors
    ///
    /// The stack refuses the device or the link does not start.
    pub async fn start(mix: &Mix, seed: u32, number: u32, link: Quiet<T>) -> Result<Self, Error> {
        let plan = Plan::new(mix, seed, number);
        let instance = FIRST_INSTANCE + number;
        let identity = DeviceIdentity::new(instance, VENDOR_ID)?
            .with_name(format!("Simulated device {instance}"));
        let objects = plan
            .values()
            .map(|(class, point, value)| object(&mix.classes()[class], class, point, value));
        let database =
            build_database_with_extra(&identity, objects.collect::<Result<Vec<_>, _>>()?)?;
        let config = ServerConfig {
            device: identity,
            ..ServerConfig::default()
        };
        // Without a clock, as a device that keeps no time. The server's own would be the system's.
        let server = BACnetServer::start_clockless(config, database, link).await?;
        Ok(Self {
            server,
            mix: mix.clone(),
            plan,
            counts: Arc::default(),
        })
    }

    /// Its data link address: the IPv4 address and the port on UDP.
    pub fn mac(&self) -> &[u8] {
        self.server.local_mac()
    }

    /// What it has done so far, for who wants to know that while it changes.
    pub fn counts(&self) -> Arc<Counts> {
        self.counts.clone()
    }

    /// Makes each change of the plan when it is due, up to and including the time `end`, and returns then. The end can
    /// still come nearer meanwhile.
    ///
    /// A change is due at a time from `begin`, never from the change before it. So a machine that stands still makes
    /// what it missed when it goes on, and is not behind afterwards.
    ///
    /// # Errors
    ///
    /// The first change that its point does not take, such as one of a point that a client took out of service.
    pub async fn change(
        &mut self,
        begin: Instant,
        mut end: watch::Receiver<Duration>,
    ) -> Result<Made, String> {
        let mut made = Made {
            changes: vec![0; self.mix.classes().len()],
            last: Duration::ZERO,
            latest: Duration::ZERO,
        };
        while let Some(change) = self.plan.next() {
            let due = begin + change.at;
            loop {
                let ends = *end.borrow_and_update();
                tokio::select! {
                    biased;
                    () = sleep_until(due.min(begin + ends)) => {
                        if change.at > ends {
                            return Ok(made);
                        }
                        break;
                    }
                    // Without its sender nobody waits for the device any more.
                    told = end.changed() => if told.is_err() {
                        return Ok(made);
                    }
                }
            }
            self.counts.begun.fetch_add(1, Ordering::SeqCst);
            self.make(change).await?;
            self.counts.made.fetch_add(1, Ordering::SeqCst);
            made.changes[change.class] += 1;
            made.last = change.at;
            made.latest = made.latest.max(due.elapsed());
        }
        Ok(made)
    }

    /// Makes one change, and sees that the point has it.
    async fn make(&self, change: Change) -> Result<(), String> {
        let class = &self.mix.classes()[change.class];
        let object = object_id(class.object, change.class, change.point);
        let object = object.map_err(|error| error.to_string())?;
        let value = on_the_wire(change.value);
        let made = match class.pulses() {
            Some(pulses) => self.server.add_pulses_local(&object, pulses).await,
            None => {
                let value = value.clone();
                self.server.set_present_value_local(&object, value).await
            }
        };
        made.map_err(|error| format!("cannot change {object}: {error}"))?;
        // At a point that a client took out of service the stack keeps a value for later and drops the pulses of an
        // accumulator, and gives no error for either.
        let database = self.server.database().read().await;
        let read =
            |it: &dyn BACnetObject| it.read_property(PropertyIdentifier::PRESENT_VALUE, None);
        if database.get(&object).and_then(|it| read(it).ok()) != Some(value) {
            return Err(format!(
                "changed {object}, which has another value than it was given"
            ));
        }
        Ok(())
    }

    /// Stops the device and waits until it has let go of its link.
    ///
    /// # Errors
    ///
    /// The link does not end as it should.
    pub async fn stop(mut self) -> Result<(), Error> {
        self.server.stop().await
    }
}

/// The object of the point `point` of the class `class`, each counted from 0: the first point of the first class is the
/// instance 1, and that of the second class 1001. A class has at most 500 points.
pub fn object_id(kind: ObjectKind, class: usize, point: u32) -> Result<ObjectIdentifier, Error> {
    let object = match kind {
        ObjectKind::AnalogInput => ObjectType::ANALOG_INPUT,
        ObjectKind::BinaryInput => ObjectType::BINARY_INPUT,
        ObjectKind::MultiStateInput => ObjectType::MULTI_STATE_INPUT,
        ObjectKind::Accumulator => ObjectType::ACCUMULATOR,
    };
    ObjectIdentifier::new(object, 1000 * class as u32 + point + 1)
}

/// A value as a client reads it.
pub fn on_the_wire(value: Value) -> PropertyValue {
    match value {
        Value::Analog(value) => PropertyValue::Real(value),
        Value::Binary(is_on) => PropertyValue::Enumerated(is_on.into()),
        Value::State(state) => PropertyValue::Unsigned(state.into()),
        Value::Total(total) => PropertyValue::Unsigned(total),
    }
}

/// The object of a point as the device begins with it.
fn object(
    of: &Class,
    class: usize,
    point: u32,
    value: Value,
) -> Result<Box<dyn BACnetObject>, Error> {
    let instance = object_id(of.object, class, point)?.instance_number();
    let name = format!("{} {}", of.name, point + 1);
    Ok(match value {
        Value::Analog(value) => {
            let mut input = AnalogInputObject::new(instance, name, of.units)?;
            input.set_present_value(value);
            input.set_cov_increment(of.cov_increment())?;
            Box::new(input)
        }
        Value::Binary(is_on) => {
            let mut input = BinaryInputObject::new(instance, name)?;
            // By itself a new one reports an alarm for as long as it is active.
            let detects = PropertyIdentifier::EVENT_DETECTION_ENABLE;
            input.write_property(detects, None, PropertyValue::Boolean(false), None)?;
            input.set_physical_input(is_on);
            Box::new(input)
        }
        Value::State(state) => {
            let states = of.states().unwrap_or(state);
            let mut input = MultiStateInputObject::new(instance, name, states)?;
            input.set_present_value(state);
            Box::new(input)
        }
        Value::Total(total) => {
            let mut meter = AccumulatorObject::new(instance, name, of.units)?;
            meter.set_present_value(total);
            Box::new(meter)
        }
    })
}
