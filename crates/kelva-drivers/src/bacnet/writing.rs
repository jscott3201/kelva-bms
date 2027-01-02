//! The half of the BACnet driver that writes.
//!
//! Every write and every release has the device for itself while it takes these steps, and stops at the
//! first that fails:
//!
//! 1. [`may_write`](WriteHalf::may_write) for a write, [`may_release`](WriteHalf::may_release) for a
//!    release.
//! 2. One request reads the device's own name, the present value, the unit and the priority array.
//! 3. It is the configured device, and the slot is empty or holds what the order says is the node's.
//! 4. The [gate](super::gate) is opened for the one request that writes. When that request is about to be
//!    handed to the link, the question of step 1 and the deadline are asked once more, and whether what was
//!    read is still [young enough](levels::levels). If it is not, the steps begin again from 2, one time at
//!    most. Nothing that writes was sent then, and the second time the order ends as
//!    [`NotSent::Outdated`].
//! 5. The device's name, the present value, the unit and the priority array are read again, as in step 2.
//!    This read alone says what came of the order. After a write, when that read confirmed the device and
//!    a point at the slot would take what it found, the present value's Status_Flags are read next,
//!    together with the device's name, in a request of their own. The [value read back](read_back) then
//!    goes with its flags and unit to the stream of each such point, as an ordinary sample. Nothing of that
//!    changes the report.
//!
//! A release reads back for the report alone and sends exactly the requests it sent before: lowering
//! authority keeps its pace however many claims end together. The value it leaves comes to the points with
//! the next regular read.
//!
//! A request that writes and gets no answer is never sent again. Each step runs for as long as
//! [`Limits::longest_call`](super::Limits::longest_call) at most, and ends when the driver is stopped. The
//! read of the flags after a write is one more such step.

mod levels;
mod read_back;
mod spot;

use std::future::pending;
use std::panic::resume_unwind;
use std::sync::Arc;
use std::time::Duration;

use bacnet_ops::{OpsError, Priority, WritePolicy};
use bacnet_transport::port::TransportPort;
use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::MonotonicTime;
use kelva_base::id::{DeviceId, PointId};
use kelva_base::supervision::Calls;
use tokio::runtime::Handle;
use tokio::time::timeout;

use self::levels::{Unread, levels};
use self::spot::{Spot, encoded};
use super::board::{Board, Call, Place, Wants};
use super::connection::Connection;
use super::gate::Passage;
use super::network::{End, Network};
use crate::contract::{
    CallError, Cause, DeviceUnit, Levels, NotSent, Operation, Outcome, Pending, ProtocolError,
    ReleaseOrder, Report, StationAddress, Value, WriteAnswer, WriteBlocked, WriteHalf, WriteOrder,
    WritePlace,
};

pub(super) struct Writer<T: TransportPort + 'static> {
    network: Arc<Network<T>>,
    /// Where the orders run.
    runtime: Handle,
}

impl<T: TransportPort + 'static> Writer<T> {
    /// # Panics
    ///
    /// Outside of a Tokio runtime.
    pub(super) fn new(network: Arc<Network<T>>) -> Self {
        Self {
            network,
            runtime: Handle::current(),
        }
    }

    /// Takes the next place in the line before the device, to be alone with it, and begins `work` in a task
    /// of its own as soon as the turn comes. The task goes on when nobody waits for it any more: what was
    /// begun on a device is brought to its end, with the read that says what came of it.
    fn in_line<V, F>(
        &self,
        work: impl FnOnce(Run<T>) -> F + Send + 'static,
    ) -> Pending<'static, Result<V, NotSent>>
    where
        V: Send + 'static,
        F: Future<Output = Result<V, NotSent>> + Send + 'static,
    {
        let network = Arc::clone(&self.network);
        let board = &network.board;
        let place = board.line.stand(Wants::ToBeAlone);
        let waits = board.calls.begin(board.settings.limits.longest_turn());
        let task = self.runtime.spawn(async move {
            let stopped = || NotSent::Blocked(WriteBlocked::NotRunning);
            let mut end = network.end_of_calls();
            tokio::select! {
                biased;
                () = end.came() => return Err(stopped()),
                () = place.turn() => {}
            }
            // From here to its first call the order waits for nothing. Only a lock that never comes free could hold it up,
            // and then no call is under way that would speak for it.
            drop(waits);
            let connection = network.connection().ok_or_else(stopped)?;
            let done = work(Run {
                network,
                connection,
                end,
            })
            .await;
            drop(place);
            done
        });
        Box::pin(async move {
            match task.await {
                Ok(result) => result,
                // A defect of the driver shows where the call was made.
                Err(error) if error.is_panic() => resume_unwind(error.into_panic()),
                // The runtime is shutting down. It is not known whether anything was sent, so there is no
                // answer, and nobody is left to wait for one.
                Err(_) => pending().await,
            }
        })
    }
}

impl<T: TransportPort + 'static> WriteHalf for Writer<T> {
    fn may_write(&self, device: DeviceId) -> Result<(), WriteBlocked> {
        self.network.board.may_write(device)
    }

    fn may_release(&self, place: &WritePlace) -> Result<(), WriteBlocked> {
        self.network.board.may_release(place.device, None)
    }

    fn losses(&self, device: DeviceId) -> u64 {
        self.network.board.losses(device)
    }

    fn in_flight(&self) -> Duration {
        // The answer is overdue by then already. The network and the device get twice that time again.
        self.network.board.settings.limits.request_timeout * 2
    }

    fn calls(&self) -> Calls {
        self.network.board.calls.clone()
    }

    fn place_of(&self, point: PointId) -> Result<WritePlace, NotSent> {
        Ok(Spot::of(&self.network.board, point)?.place)
    }

    fn place_named(&self, text: &str) -> Result<WritePlace, NotSent> {
        Ok(Spot::named(&self.network.board, text)?.place)
    }

    fn address_of(&self, device: DeviceId) -> Option<StationAddress> {
        let settings = &self.network.board.settings;
        (device == settings.device).then(|| settings.station.clone())
    }

    fn as_sent(&self, point: PointId, value: &Value) -> Result<Value, NotSent> {
        Ok(encoded(Spot::of(&self.network.board, point)?.address, value)?.1)
    }

    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        let WriteOrder {
            claim: _,
            point,
            place,
            value,
            unit,
            level,
            ours,
            deadline,
        } = order;
        self.in_line(move |run| async move {
            let spot = Spot::of(&run.network.board, point)?;
            if spot.place != place {
                return Err(NotSent::Moved);
            }
            let (encoded, sent) = encoded(spot.address, &value)?;
            // What the ledger holds has to be what the device is given.
            if sent != value {
                return Err(NotSent::ValueNotHeld);
            }
            let change = Change::Write { unit, deadline };
            run.carry_out(spot, level, encoded, ours, change).await
        })
    }

    fn release(&self, order: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        let ReleaseOrder {
            claim: _,
            place,
            level,
            ours,
        } = order;
        self.in_line(move |run| async move {
            let spot = Spot::at(&run.network.board, &place)?;
            let change = Change::Release;
            run.carry_out(spot, level, PropertyValue::Null, ours, change)
                .await
        })
    }

    fn inspect(&self, place: WritePlace) -> Pending<'static, Result<Levels, NotSent>> {
        self.in_line(move |run| run.look(place))
    }
}

/// One order, or one look, while it has its turn.
struct Run<T: TransportPort + 'static> {
    network: Arc<Network<T>>,
    /// The link that was open when the turn came. It is not closed for a new one before the order is done.
    connection: Arc<Connection<T>>,
    end: End,
}

/// What a request that writes does, and what has to be true for it beside the slot.
#[derive(Clone, Copy)]
enum Change {
    Write {
        /// The unit of the value.
        unit: Option<DeviceUnit>,
        /// When it must be done.
        deadline: MonotonicTime,
    },
    Release,
}

/// One request that writes.
struct Work {
    spot: Spot,
    priority: Priority,
    value: PropertyValue,
    ours: Vec<Value>,
    change: Change,
}

impl<T: TransportPort + 'static> Run<T> {
    async fn look(mut self, place: WritePlace) -> Result<Levels, NotSent> {
        let board = &self.network.board;
        let spot = Spot::at(board, &place)?;
        let may_look = board.may_release(place.device, None);
        may_look.map_err(NotSent::Blocked)?;
        let cause = Cause::CommandAuthority;
        let call = board.begin(Some(place.device), cause, Operation::Inspect);
        let seen = levels(board, &self.connection, &call, &spot, &mut self.end).await;
        let outcome = match &seen {
            Ok(_) => Outcome::Answered,
            Err(Unread::Call(error)) => outcome_of_call(error),
            Err(Unread::NoLevels) => Outcome::AnsweredInPart { problems: 1 },
        };
        call.end(board.clock.now(), outcome, Vec::new());
        Ok(seen?.levels)
    }

    async fn carry_out(
        mut self,
        spot: Spot,
        level: Option<u8>,
        value: PropertyValue,
        ours: Vec<Value>,
        change: Change,
    ) -> Result<Report, NotSent> {
        // The stack refuses the same priorities by itself: 1, 2, 5 and 6.
        let policy = WritePolicy::default();
        let priority = level.and_then(|level| Priority::new(level).ok());
        let priority = priority.filter(|priority| policy.allows(*priority));
        let work = Work {
            priority: priority.ok_or(NotSent::NotCommandable)?,
            spot,
            value,
            ours,
            change,
        };
        let network = Arc::clone(&self.network);
        let (board, device) = (&network.board, work.spot.place.device);
        may_go(&network, device, change, None)?;
        let operation = match change {
            Change::Write { .. } => Operation::Write,
            Change::Release => Operation::Release,
        };
        let call = board.begin(Some(device), Cause::CommandAuthority, operation);
        let mut done = self.steps(&call, &work).await;
        if done == Err(NotSent::Outdated) {
            done = self.steps(&call, &work).await;
        }
        let outcome = match &done {
            Err(why) => outcome_of(why),
            Ok(report) => outcome_of_report(report),
        };
        call.end(board.clock.now(), outcome, Vec::new());
        done
    }

    /// The steps 2 to 5, and after a write the value read back for the points at the slot.
    /// [`NotSent::Outdated`] says that they may begin again.
    async fn steps(&mut self, call: &Call<'_>, work: &Work) -> Result<Report, NotSent> {
        let (board, connection) = (&self.network.board, &*self.connection);
        let (spot, end) = (&work.spot, &mut self.end);
        let began = board.mark().place;
        let seen = levels(board, connection, call, spot, end).await?;
        let (before, until) = (seen.levels, seen.until);
        if let Change::Write { unit, .. } = work.change
            && !spot.takes_unit(unit, &seen.unit)
        {
            return Err(NotSent::UnitDiffers);
        }
        match before.at(Some(work.priority.get())) {
            Some(Ok(value)) if work.ours.iter().any(|ours| is_same(ours, value)) => {}
            Some(_) => return Err(NotSent::SlotTaken(before)),
            None if matches!(work.change, Change::Release) => {
                return Err(NotSent::SlotEmpty(before));
            }
            None => {}
        }

        let allowed = spot.request(&work.value, work.priority)?;
        let (network, device, change) = (Arc::clone(&self.network), spot.place.device, work.change);
        let question = move || {
            may_go(&network, device, change, Some(began))?;
            let is_young = network.board.clock.now().monotonic() < until;
            if is_young {
                Ok(())
            } else {
                Err(NotSent::Outdated)
            }
        };
        let opening = connection.gate.open(allowed, Box::new(question));
        let sent = connection.charge(call, send(connection, work));
        let sent = in_time(board, sent, end).await;
        let taken = match opening.close() {
            Passage::Handed { taken } => taken,
            Passage::Stopped(why) => return Err(why),
            // It ended before a request came to the link.
            Passage::Unused => {
                return Err(match sent {
                    Err(CallError::NotRunning) => NotSent::Blocked(WriteBlocked::NotRunning),
                    Err(_) => NotSent::TooLate,
                    Ok(Ok(())) => NotSent::LinkFailed(before),
                    Ok(Err(error)) => {
                        connection.why(&error).await;
                        NotSent::LinkFailed(before)
                    }
                });
            }
        };
        let answer = match sent {
            Ok(Ok(())) => WriteAnswer::Accepted,
            Ok(Err(error)) => answer_of(&error),
            // Whoever does not wait for the end of it does not know what the device says.
            Err(_) => WriteAnswer::Nothing,
        };
        // Where the read back begins, and the time of its sample.
        let reading = board.mark();
        let after = levels(board, connection, call, spot, end).await;
        if let Ok(seen) = &after
            && let Change::Write { .. } = work.change
        {
            read_back::publish(board, connection, call, spot, seen, reading, end).await;
        }
        Ok(Report {
            before,
            taken,
            answer,
            after: after
                .map(|seen| seen.levels)
                .map_err(|unread| match unread {
                    Unread::Call(error) => error,
                    Unread::NoLevels => CallError::Unreadable,
                }),
        })
    }
}

/// Whether the request may go out now, by everything but the slot. `since` is where the question began that
/// told who is there.
fn may_go<T: TransportPort + 'static>(
    network: &Network<T>,
    device: DeviceId,
    change: Change,
    since: Option<Place>,
) -> Result<(), NotSent> {
    let board = &network.board;
    match change {
        Change::Write { deadline, .. } => {
            board.may_write(device).map_err(NotSent::Blocked)?;
            if board.clock.now().monotonic() >= deadline {
                return Err(NotSent::TooLate);
            }
            Ok(())
        }
        Change::Release => board.may_release(device, since).map_err(NotSent::Blocked),
    }
}

/// What `step` gives, unless the driver is stopped or the longest time for a call is over before. Every step of an order
/// goes through here, so whoever waits for the order sees each of them begin and end.
async fn in_time<F: Future>(board: &Board, step: F, end: &mut End) -> Result<F::Output, CallError> {
    let longest = board.settings.limits.longest_call;
    let _call = board.calls.begin(longest);
    tokio::select! {
        biased;
        () = end.came() => Err(CallError::NotRunning),
        done = timeout(longest, step) => done.map_err(|_| CallError::TookTooLong),
    }
}

/// Whether the slot holds what the node put there. A device may make of a value what is no number, and that
/// is not equal to itself. It is the node's all the same when it is the same to the last bit.
fn is_same(ours: &Value, found: &Value) -> bool {
    match (ours, found) {
        (Value::Number(ours), Value::Number(found)) if ours.is_nan() => {
            ours.to_bits() == found.to_bits()
        }
        _ => ours == found,
    }
}

/// Sends the one request that writes, and waits for what the device says to it.
async fn send<T: TransportPort + 'static>(
    connection: &Connection<T>,
    work: &Work,
) -> Result<(), OpsError> {
    let device = &connection.device;
    let property = work.spot.address.0;
    let priority = work.priority;
    match work.change {
        Change::Write { .. } => {
            let value = work.value.clone();
            device.write(property, value, Some(priority)).await?;
        }
        Change::Release => {
            device.relinquish(property.object, priority).await?;
        }
    }
    Ok(())
}

fn answer_of(error: &OpsError) -> WriteAnswer {
    // The stack reads the slots itself after a release. That may fail when the release did not. Where the end of the
    // link cuts that read off before it went out, the answer to the release is lost with it.
    if error.written().is_some() {
        return WriteAnswer::Accepted;
    }
    error.remote().map_or(WriteAnswer::Nothing, |error| {
        WriteAnswer::Refused(ProtocolError::Bacnet(error.into()))
    })
}

/// What the exchange log says of a call that sent nothing that writes.
fn outcome_of(why: &NotSent) -> Outcome {
    match why {
        NotSent::Unread(error) => outcome_of_call(error),
        NotSent::LinkFailed(_) => Outcome::LinkFailed,
        _ => Outcome::Withheld,
    }
}

/// What the exchange log says of a call that sent the request that writes. The device's answer to that one
/// comes first: what failed of the read after it must not look like what became of the write.
const fn outcome_of_report(report: &Report) -> Outcome {
    match (report.answer, &report.after) {
        (WriteAnswer::Refused(error), _) => Outcome::Refused(error),
        (WriteAnswer::Accepted, Ok(_)) => Outcome::Answered,
        (WriteAnswer::Accepted, Err(_)) => Outcome::AnsweredInPart { problems: 1 },
        // Neither of these is an answer to the write.
        (WriteAnswer::Nothing, Ok(_) | Err(CallError::Refused(_) | CallError::Unreadable)) => {
            Outcome::NoAnswer
        }
        (WriteAnswer::Nothing, Err(error)) => outcome_of_call(error),
    }
}

pub(super) const fn outcome_of_call(error: &CallError) -> Outcome {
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

    use std::time::UNIX_EPOCH;

    use bacnet_transport::any::AnyTransport;
    use kelva_base::clock::SimulatedClock;
    use kelva_base::supervision::Heartbeat;
    use tokio::time::sleep;

    use super::*;
    use crate::bacnet::board::tests::board;

    /// Whoever is before the order keeps its place for longer than anybody may. Nothing ends the wait of the order for
    /// that, so it has to show.
    #[tokio::test(start_paused = true)]
    async fn an_order_whose_turn_does_not_come_in_the_longest_time_is_silent_from_there_on() {
        let second = Duration::from_secs(1);
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let _before = board.line.stand(Wants::ToRead);
        let writer = Writer::new(Arc::new(Network::<AnyTransport>::new(board)));
        let calls = writer.calls();
        let order = writer.in_line(|_| async { Ok(()) });
        let heartbeat = Heartbeat::default();
        let mut pulse = heartbeat.pulse();
        let shows = async {
            let mut passed = 0;
            while passed < 60 && pulse.look(second) < 10 * second {
                sleep(second).await;
                passed += 1;
            }
            passed
        };
        let shows = tokio::select! {
            _ = heartbeat.while_calling(&calls, order) => panic!("its turn does not come"),
            after = shows => after,
        };
        // The longest call of a read, a second to close the link, and ten seconds of silence.
        assert!((23..=26).contains(&shows), "{shows}");
    }

    #[test]
    fn the_log_says_what_the_device_answered_to_the_write_also_when_the_read_after_it_failed() {
        let levels = Levels {
            in_use: Vec::new(),
            present: Ok(Value::Number(20.0)),
            read: SimulatedClock::starting_at(UNIX_EPOCH).clock().now(),
        };
        let read_only =
            ProtocolError::Bacnet(crate::contract::BacnetError::Error { class: 2, code: 40 });
        let denied =
            ProtocolError::Bacnet(crate::contract::BacnetError::Error { class: 2, code: 27 });
        let (refused, part) = (
            WriteAnswer::Refused(read_only),
            Outcome::AnsweredInPart { problems: 1 },
        );
        let (accepted, nothing) = (WriteAnswer::Accepted, WriteAnswer::Nothing);
        for (answer, after, outcome) in [
            (accepted, Ok(()), Outcome::Answered),
            (accepted, Err(CallError::NoAnswer), part),
            (accepted, Err(CallError::WrongDevice), part),
            (refused, Ok(()), Outcome::Refused(read_only)),
            (
                refused,
                Err(CallError::NoAnswer),
                Outcome::Refused(read_only),
            ),
            (nothing, Ok(()), Outcome::NoAnswer),
            (nothing, Err(CallError::Refused(denied)), Outcome::NoAnswer),
            (nothing, Err(CallError::Unreadable), Outcome::NoAnswer),
            (nothing, Err(CallError::WrongDevice), Outcome::WrongDevice),
            (nothing, Err(CallError::LinkFailed), Outcome::LinkFailed),
            (nothing, Err(CallError::NotRunning), Outcome::Abandoned),
        ] {
            let report = Report {
                before: levels.clone(),
                taken: true,
                answer,
                after: after.map(|()| levels.clone()),
            };
            assert_eq!(outcome_of_report(&report), outcome, "{report:?}");
        }
    }
}
