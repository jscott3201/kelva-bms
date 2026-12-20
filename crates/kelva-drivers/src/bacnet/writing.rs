//! The half of the BACnet driver that writes.
//!
//! Every write and every release takes these steps in one turn, and stops at the first that fails:
//!
//! 1. [`may_write`](WriteHalf::may_write).
//! 2. One request reads the device's own name, the priority array, the present value and the unit.
//! 3. It is the configured device, and the slot is empty or holds what the order says is the node's.
//! 4. The [gate](super::gate) is opened for one request that writes. When that request is about to be
//!    handed to the link, `may_write` and the deadline are asked once more.
//! 5. The device's name and the priority array are read again.
//!
//! The request may have to wait for another one to the same device. If that one is answered, the answer says
//! which device gave it. If it is not, the device may have been exchanged. So what was read in step 2 counts
//! for half the time after which a request is given up: past that the steps begin again from 2, one time at
//! most. Nothing that writes was sent then.
//!
//! A request that writes and gets no answer is never sent again. Each step runs for as long as
//! [`Limits::longest_call`](super::Limits::longest_call) at most, and ends when the driver is stopped.

use std::future::pending;
use std::panic::resume_unwind;
use std::sync::Arc;
use std::time::Duration;

use bacnet_ops::write::commands;
use bacnet_ops::{OpsError, Priority, PropertyRef, Reading, WritePolicy};
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::{ErrorClass, ErrorCode, ObjectType, PropertyIdentifier};
use bacnet_types::error::RemoteError;
use bacnet_types::primitives::PropertyValue;
use kelva_base::id::{DeviceId, PointId};
use tokio::sync::watch;
use tokio::time::timeout;

use super::board::Call;
use super::connection::{Connection, Why};
use super::gate::Passage;
use super::network::Network;
use super::values::{ObjectAddress, point_value, problem_of, reading_of, unit_of, value_of};
use crate::contract::{
    CallError, Cause, DeviceIdentity, DeviceUnit, Levels, NotSent, Operation, Outcome, Pending,
    PointAddress, ProtocolError, ReadProblem, ReleaseOrder, Report, Value, WriteAnswer,
    WriteBlocked, WriteHalf, WriteOrder, WritePlace,
};

pub(super) struct Writer<T: TransportPort + 'static>(pub(super) Arc<Network<T>>);

impl<T: TransportPort + 'static> WriteHalf for Writer<T> {
    fn may_write(&self, device: DeviceId) -> Result<(), WriteBlocked> {
        self.0.board.may_write(device)
    }

    fn losses(&self) -> u64 {
        self.0.board.losses()
    }

    fn place_of(&self, point: PointId) -> Result<WritePlace, NotSent> {
        Ok(self.spot(point)?.place)
    }

    fn as_sent(&self, point: PointId, value: &Value) -> Result<Value, NotSent> {
        Ok(encoded(self.spot(point)?.address, value)?.1)
    }

    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.apart(|writer| async move {
            let (value, sent) = encoded(writer.spot(order.point)?.address, &order.value)?;
            // What the ledger holds has to be what the device is given.
            if sent != order.value {
                return Err(NotSent::ValueNotHeld);
            }
            let (clock, deadline) = (writer.0.board.clock.clone(), order.deadline);
            let work = Work {
                point: order.point,
                place: order.place,
                level: order.level,
                ours: order.ours,
                change: Change::Write {
                    value,
                    unit: order.unit,
                },
                is_in_time: Arc::new(move || clock.now().monotonic() < deadline),
            };
            writer.carry_out(work).await
        })
    }

    fn release(&self, order: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        let work = Work {
            point: order.point,
            place: order.place,
            level: order.level,
            ours: order.ours,
            change: Change::Release,
            is_in_time: Arc::new(|| true),
        };
        self.apart(|writer| async move { writer.carry_out(work).await })
    }

    fn inspect(
        &self,
        point: PointId,
        place: WritePlace,
    ) -> Pending<'static, Result<Levels, NotSent>> {
        self.apart(|writer| async move { writer.look(point, place).await })
    }
}

impl<T: TransportPort + 'static> Clone for Writer<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

/// One request that writes, and what has to be true before it goes out.
struct Work {
    point: PointId,
    place: WritePlace,
    level: Option<u8>,
    ours: Vec<Value>,
    change: Change,
    is_in_time: Arc<dyn Fn() -> bool + Send + Sync>,
}

enum Change {
    Write {
        value: PropertyValue,
        /// The unit that the device has to have the point in.
        unit: Option<DeviceUnit>,
    },
    Release,
}

/// What was read is too old to write by.
const OUTDATED: NotSent = NotSent::Unread(CallError::TookTooLong);

/// A point that can be commanded.
struct Spot {
    place: WritePlace,
    address: ObjectAddress,
}

/// Why the levels of a point could not be read.
enum Unread {
    Call(CallError),
    /// The object has no priority array.
    NoLevels,
}

impl From<Unread> for NotSent {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::Call(error) => Self::Unread(error),
            Unread::NoLevels => Self::NotCommandable,
        }
    }
}

/// The levels of a point, and the unit that its device has it in.
struct Seen {
    levels: Levels,
    unit: Result<Option<DeviceUnit>, ReadProblem>,
}

impl<T: TransportPort + 'static> Writer<T> {
    /// Runs `call` in a task of its own from the first poll on. The task goes on when nobody waits for it
    /// any more: what was begun on a device is brought to its end, with the read that says what came of it.
    fn apart<V, F>(&self, call: impl FnOnce(Self) -> F) -> Pending<'static, Result<V, NotSent>>
    where
        V: Send + 'static,
        F: Future<Output = Result<V, NotSent>> + Send + 'static,
    {
        let call = call(self.clone());
        Box::pin(async move {
            match tokio::spawn(call).await {
                Ok(result) => result,
                // A defect of the driver shows where the call was made.
                Err(error) if error.is_panic() => resume_unwind(error.into_panic()),
                // The runtime is shutting down. It is not known whether anything was sent, so there is no
                // answer, and nobody is left to wait for one.
                Err(_) => pending().await,
            }
        })
    }

    /// Where `point` is, if it can be commanded.
    fn spot(&self, point: PointId) -> Result<Spot, NotSent> {
        let board = &self.0.board;
        let targets = board.targets_of(&[point]).map_err(NotSent::NotCollected)?;
        let target = targets.first().ok_or(NotSent::NotCollected(point))?;
        let address = target.address;
        let object = address.0.object;
        let is_present_value =
            address.0.property == PropertyIdentifier::PRESENT_VALUE && address.0.index.is_none();
        if !is_present_value || !COMMANDABLE.contains(&object.object_type()) {
            return Err(NotSent::NotCommandable);
        }
        let object_type = u16::try_from(object.object_type().to_raw());
        let object_type = object_type.map_err(|_| NotSent::NotCommandable)?;
        Ok(Spot {
            place: WritePlace {
                device: board.settings.device,
                identity: DeviceIdentity::Bacnet(board.settings.identity.instance_number()),
                address: PointAddress::present_value(object_type, object.instance_number()),
            },
            address,
        })
    }

    async fn look(&self, point: PointId, place: WritePlace) -> Result<Levels, NotSent> {
        let mut end = self.0.end_of_calls();
        let spot = self.spot(point)?;
        if spot.place != place {
            return Err(NotSent::Moved);
        }
        let board = &self.0.board;
        let (_turn, connection) = self.turn(&mut end).await?;
        board.may_write(place.device).map_err(NotSent::Blocked)?;
        let cause = Cause::CommandAuthority;
        let call = board.begin(Some(place.device), cause, Operation::Inspect);
        let seen = self.levels(&connection, &call, &spot, &mut end).await;
        let seen = seen.map(|seen| seen.levels).map_err(NotSent::from);
        let outcome = seen.as_ref().map_or_else(outcome_of, |_| Outcome::Answered);
        call.end(board.clock.now(), outcome, Vec::new());
        seen
    }

    async fn carry_out(&self, work: Work) -> Result<Report, NotSent> {
        let mut end = self.0.end_of_calls();
        let spot = self.spot(work.point)?;
        if spot.place != work.place {
            return Err(NotSent::Moved);
        }
        // The stack refuses the same priorities by itself: 1, 2, 5 and 6.
        let policy = WritePolicy::default();
        let priority = work.level.and_then(|level| Priority::new(level).ok());
        let priority = priority.filter(|priority| policy.allows(*priority));
        let priority = priority.ok_or(NotSent::NotCommandable)?;
        let board = &self.0.board;
        let device = work.place.device;
        let (_turn, connection) = self.turn(&mut end).await?;
        board.may_write(device).map_err(NotSent::Blocked)?;
        let operation = match work.change {
            Change::Write { .. } => Operation::Write,
            Change::Release => Operation::Release,
        };
        let call = board.begin(Some(device), Cause::CommandAuthority, operation);
        let mut done = self
            .steps(&connection, &call, &spot, &work, priority, &mut end)
            .await;
        if done == Err(OUTDATED) {
            done = self
                .steps(&connection, &call, &spot, &work, priority, &mut end)
                .await;
        }
        let outcome = match &done {
            Err(why) => outcome_of(why),
            Ok(report) => match (report.answer, &report.after) {
                (_, Err(error)) => outcome_of_call(error),
                (WriteAnswer::Refused(error), _) => Outcome::Refused(error),
                (WriteAnswer::Nothing, _) => Outcome::NoAnswer,
                (WriteAnswer::Accepted, _) => Outcome::Answered,
            },
        };
        call.end(board.clock.now(), outcome, Vec::new());
        done
    }

    /// The steps 2 to 5. [`OUTDATED`] says that nothing was sent, and that they may begin again.
    async fn steps(
        &self,
        connection: &Connection<T>,
        call: &Call<'_>,
        spot: &Spot,
        work: &Work,
        priority: Priority,
        end: &mut watch::Receiver<()>,
    ) -> Result<Report, NotSent> {
        let seen = self.levels(connection, call, spot, end).await?;
        let before = seen.levels;
        if let Change::Write {
            unit: Some(unit), ..
        } = &work.change
            && seen.unit != Ok(Some(*unit))
        {
            return Err(NotSent::UnitDiffers);
        }
        match before.at(Some(priority.get())) {
            Some(Ok(value)) if work.ours.contains(value) => {}
            Some(_) => return Err(NotSent::SlotTaken(before)),
            None if matches!(work.change, Change::Release) => {
                return Err(NotSent::SlotEmpty(before));
            }
            None => {}
        }

        let (network, device) = (Arc::clone(&self.0), work.place.device);
        let (is_in_time, read) = (Arc::clone(&work.is_in_time), before.read);
        connection.gate.open(Box::new(move || {
            let board = &network.board;
            board.may_write(device).map_err(NotSent::Blocked)?;
            if !is_in_time() {
                return Err(NotSent::TooLate);
            }
            let now = board.clock.now().monotonic();
            let age = now.checked_duration_since(read.monotonic());
            if age.unwrap_or(Duration::MAX) < board.settings.limits.request_timeout / 2 {
                Ok(())
            } else {
                Err(OUTDATED)
            }
        }));
        let request = call.charge(request(connection, spot, &work.change, priority));
        let answer = self.in_time(request, end).await;
        match connection.gate.close() {
            Passage::Passed => {}
            Passage::Stopped(why) => return Err(why),
            Passage::Unused => return Err(NotSent::LinkFailed(before)),
        }
        let after = self.levels(connection, call, spot, end).await;
        Ok(Report {
            before,
            // Whoever does not wait for the end of it does not know what the device says.
            answer: answer.unwrap_or(WriteAnswer::Nothing),
            after: after
                .map(|seen| seen.levels)
                .map_err(|unread| match unread {
                    Unread::Call(error) => error,
                    Unread::NoLevels => CallError::Unreadable,
                }),
        })
    }

    /// Waits for the turn of command authority, and gives the link that is open then.
    async fn turn(
        &self,
        end: &mut watch::Receiver<()>,
    ) -> Result<(super::board::Turn<'_>, Arc<Connection<T>>), NotSent> {
        let stopped = || NotSent::Blocked(WriteBlocked::NotRunning);
        let turn = self.0.board.turns.one(Cause::CommandAuthority);
        let turn = tokio::select! {
            biased;
            _ = end.changed() => return Err(stopped()),
            turn = turn => turn,
        };
        let connection = self.0.connection().ok_or_else(stopped)?;
        Ok((turn, connection))
    }

    /// What `step` gives, unless the driver is stopped or the time for a call is over before.
    async fn in_time<F: Future>(
        &self,
        step: F,
        end: &mut watch::Receiver<()>,
    ) -> Result<F::Output, CallError> {
        let longest = self.0.board.settings.limits.longest_call;
        tokio::select! {
            biased;
            _ = end.changed() => Err(CallError::NotRunning),
            done = timeout(longest, step) => done.map_err(|_| CallError::TookTooLong),
        }
    }

    /// Reads who the device is and what each of its levels holds for the point. The board hears of another
    /// device at once.
    async fn levels(
        &self,
        connection: &Connection<T>,
        call: &Call<'_>,
        spot: &Spot,
        end: &mut watch::Receiver<()>,
    ) -> Result<Seen, Unread> {
        let board = &self.0.board;
        let array = PropertyRef::new(spot.address.0.object, PropertyIdentifier::PRIORITY_ARRAY);
        let wanted = [Some(array), Some(spot.address.0), spot.address.unit()];
        let asked = connection.ask(call, None, wanted.into_iter().flatten());
        let asked = self.in_time(asked, end).await.map_err(Unread::Call)?;
        let ended = board.mark();
        let readings = asked.map_err(|(why, _)| {
            if let Why::WrongDevice { instance } = why {
                board.found_another(ended, instance);
            }
            Unread::Call(why.into())
        })?;
        let longest = board.settings.limits.longest_text;
        let present = value_of(spot.address, reading_of(spot.address.0, &readings), longest);
        let in_use = in_use(spot.address, reading_of(array, &readings), longest)?;
        Ok(Seen {
            unit: unit_of(spot.address, &present, &readings),
            levels: Levels {
                in_use,
                present,
                read: ended.at,
            },
        })
    }
}

/// The one request that writes, and what the device says to it.
async fn request<T: TransportPort + 'static>(
    connection: &Connection<T>,
    spot: &Spot,
    change: &Change,
    priority: Priority,
) -> WriteAnswer {
    let device = &connection.device;
    let property = spot.address.0;
    let done = match change {
        Change::Write { value, .. } => device
            .write(property, value.clone(), Some(priority))
            .await
            .map(drop),
        Change::Release => device.relinquish(property.object, priority).await.map(drop),
    };
    match done {
        Ok(()) => WriteAnswer::Accepted,
        Err(error) => answer_of(&error),
    }
}

fn answer_of(error: &OpsError) -> WriteAnswer {
    // The stack reads the slots itself after a release. That may fail when the release did not.
    if error.written().is_some() {
        return WriteAnswer::Accepted;
    }
    error.remote().map_or(WriteAnswer::Nothing, |error| {
        WriteAnswer::Refused(ProtocolError::Bacnet(error.into()))
    })
}

/// The objects whose present value the node commands. The standard makes the outputs commandable, and the
/// others where they have a priority array.
const COMMANDABLE: [ObjectType; 6] = [
    ObjectType::ANALOG_OUTPUT,
    ObjectType::ANALOG_VALUE,
    ObjectType::BINARY_OUTPUT,
    ObjectType::BINARY_VALUE,
    ObjectType::MULTI_STATE_OUTPUT,
    ObjectType::MULTI_STATE_VALUE,
];

/// `value` as the object at `address` is given it, and the same as it reads when it comes back.
fn encoded(address: ObjectAddress, value: &Value) -> Result<(PropertyValue, Value), NotSent> {
    let object_type = address.0.object.object_type();
    let is_one_of = |types: [ObjectType; 2]| types.contains(&object_type);
    let encoded = match *value {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the device holds the nearest number of this size"
        )]
        Value::Number(number)
            if is_one_of([ObjectType::ANALOG_OUTPUT, ObjectType::ANALOG_VALUE]) =>
        {
            let nearest = number as f32;
            if !nearest.is_finite() {
                return Err(NotSent::ValueNotHeld);
            }
            PropertyValue::Real(nearest)
        }
        Value::Boolean(state)
            if is_one_of([ObjectType::BINARY_OUTPUT, ObjectType::BINARY_VALUE]) =>
        {
            PropertyValue::Enumerated(state.into())
        }
        // The states are numbered from 1.
        Value::Multistate(state @ 1..)
            if is_one_of([
                ObjectType::MULTI_STATE_OUTPUT,
                ObjectType::MULTI_STATE_VALUE,
            ]) =>
        {
            PropertyValue::Unsigned(state)
        }
        _ => return Err(NotSent::ValueNotHeld),
    };
    let back = point_value(address, encoded.clone(), 0).map_err(|_| NotSent::ValueNotHeld)?;
    Ok((encoded, back))
}

/// The levels that are in use with what each holds, the strongest first.
type InUse = Vec<(u8, Result<Value, ReadProblem>)>;

fn in_use(
    address: ObjectAddress,
    array: Option<&Reading>,
    longest_text: usize,
) -> Result<InUse, Unread> {
    let unreadable = || Unread::Call(CallError::Unreadable);
    let array = array.ok_or_else(unreadable)?;
    let array = array.value.as_ref().map_err(|error| {
        let no_array = RemoteError::Error {
            class: ErrorClass::PROPERTY,
            code: ErrorCode::UNKNOWN_PROPERTY,
        };
        match problem_of(error) {
            ReadProblem::Refused(error) if error == ProtocolError::Bacnet(no_array.into()) => {
                Unread::NoLevels
            }
            ReadProblem::Refused(error) => Unread::Call(CallError::Refused(error)),
            _ => unreadable(),
        }
    })?;
    let slots = commands(&array.raw).ok_or_else(unreadable)?;
    let in_use = (1..)
        .zip(slots)
        .filter(|(_, slot)| *slot != PropertyValue::Null);
    Ok(in_use
        .map(|(level, slot)| (level, point_value(address, slot, longest_text)))
        .collect())
}

/// What the exchange log says of a call that sent nothing that writes.
fn outcome_of(why: &NotSent) -> Outcome {
    match why {
        NotSent::Unread(error) => outcome_of_call(error),
        NotSent::LinkFailed(_) => Outcome::LinkFailed,
        _ => Outcome::Answered,
    }
}

const fn outcome_of_call(error: &CallError) -> Outcome {
    match error {
        CallError::NoAnswer => Outcome::NoAnswer,
        CallError::NoRoute => Outcome::NoRoute,
        CallError::Refused(error) => Outcome::Refused(*error),
        CallError::Unreadable => Outcome::Unreadable,
        CallError::WrongDevice => Outcome::WrongDevice,
        CallError::LinkFailed => Outcome::LinkFailed,
        _ => Outcome::Abandoned,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use bacnet_types::primitives::ObjectIdentifier;

    use super::*;

    fn address(object_type: ObjectType) -> ObjectAddress {
        let object = ObjectIdentifier::new(object_type, 1).unwrap();
        ObjectAddress(PropertyRef::new(object, PropertyIdentifier::PRESENT_VALUE))
    }

    #[test]
    fn a_value_is_given_as_the_object_takes_it_and_comes_back_as_the_same() {
        let on = Value::Boolean(true);
        let state = Value::Multistate(3);
        for (object_type, value, sent) in [
            (
                ObjectType::ANALOG_OUTPUT,
                Value::Number(21.5),
                PropertyValue::Real(21.5),
            ),
            (
                ObjectType::ANALOG_VALUE,
                Value::Number(0.1),
                PropertyValue::Real(0.1),
            ),
            (
                ObjectType::BINARY_OUTPUT,
                on.clone(),
                PropertyValue::Enumerated(1),
            ),
            (ObjectType::BINARY_VALUE, on, PropertyValue::Enumerated(1)),
            (
                ObjectType::MULTI_STATE_OUTPUT,
                state.clone(),
                PropertyValue::Unsigned(3),
            ),
            (
                ObjectType::MULTI_STATE_VALUE,
                state,
                PropertyValue::Unsigned(3),
            ),
        ] {
            let (encoded, back) = encoded(address(object_type), &value).unwrap();
            assert_eq!(encoded, sent, "{object_type}");
            let expected = match value {
                Value::Number(0.1) => Value::Number(f64::from(0.1_f32)),
                other => other,
            };
            assert_eq!(back, expected, "{object_type}");
        }
    }

    #[test]
    fn a_value_that_the_object_cannot_hold_is_not_given_to_it() {
        let number = Value::Number(1.0);
        for (object_type, value) in [
            (ObjectType::ANALOG_VALUE, Value::Boolean(true)),
            (ObjectType::ANALOG_VALUE, Value::Multistate(1)),
            (ObjectType::ANALOG_VALUE, Value::Number(f64::NAN)),
            // It is finite, and infinite for the device.
            (ObjectType::ANALOG_VALUE, Value::Number(1e300)),
            (ObjectType::BINARY_OUTPUT, number.clone()),
            (ObjectType::MULTI_STATE_VALUE, number.clone()),
            (ObjectType::MULTI_STATE_VALUE, Value::Multistate(0)),
            (ObjectType::ANALOG_INPUT, number),
        ] {
            let refused = encoded(address(object_type), &value);
            assert_eq!(
                refused,
                Err(NotSent::ValueNotHeld),
                "{object_type} {value:?}"
            );
        }
    }
}
