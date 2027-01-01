//! The halves of the BACnet driver that change nothing on a device.

use std::collections::BTreeMap;
use std::panic::resume_unwind;
use std::sync::Arc;

use bacnet_ops::client::MAX_OBJECTS;
use bacnet_ops::{Discover, InventoryOptions, PointRecord, PropertyError, PropertyRef, Reading};
use bacnet_transport::port::TransportPort;
use bacnet_types::data_link::DataLink;
use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_base::id::{DeviceId, PointId};
use tokio::runtime::Handle;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout, timeout_at};

use super::board::{Call, InLine, Mark, Turn, Wants};
use super::connection::{Connection, MOST_POINTS, Why, answered};
use super::network::Network;
use super::scanning::discover;
use super::settings::station_address;
use super::values::{is_unknown_object, problem_of, reading_of};
use super::writing::outcome_of_call;
use crate::contract::{
    CallError, Cause, CollectionState, DeviceFacts, DeviceIdentity, DeviceText, DeviceUnit,
    DiagnoseHalf, ExchangeId, ExchangePage, FoundDevice, FoundPoint, FrameTap, HealthCopy,
    Inventory, NetworkHealth, NotOffered, Operation, Outcome, Pending, PointAddress, PointSource,
    Principal, PropertyProblem, ReadHalf, ReadProblem, Sample, ScanScope, ToolReport, UnreadObject,
    Updates, WatchRefused,
};

/// What an inventory asks the device about itself.
const FACTS: [PropertyIdentifier; 4] = [
    PropertyIdentifier::OBJECT_NAME,
    PropertyIdentifier::VENDOR_NAME,
    PropertyIdentifier::MODEL_NAME,
    PropertyIdentifier::FIRMWARE_REVISION,
];

pub(super) struct Reader<T: TransportPort + 'static> {
    network: Arc<Network<T>>,
    /// Where the calls run.
    runtime: Handle,
}

impl<T: TransportPort + 'static> Reader<T> {
    /// # Panics
    ///
    /// Outside of a Tokio runtime.
    pub(super) fn new(network: Arc<Network<T>>) -> Self {
        Self {
            network,
            runtime: Handle::current(),
        }
    }
}

impl<T: TransportPort + 'static> Clone for Reader<T> {
    fn clone(&self) -> Self {
        Self {
            network: Arc::clone(&self.network),
            runtime: self.runtime.clone(),
        }
    }
}

impl<T: TransportPort + 'static> ReadHalf for Reader<T> {
    fn scan(
        &self,
        scope: ScanScope,
        cause: Cause,
    ) -> Pending<'_, Result<Vec<FoundDevice>, CallError>> {
        self.apart(|reader| async move { reader.scan(scope, cause).await })
    }

    fn inventory(
        &self,
        device: DeviceId,
        cause: Cause,
    ) -> Pending<'_, Result<Inventory, CallError>> {
        self.apart(|reader| async move { reader.inventory(device, cause).await })
    }

    fn watch(&self, points: Vec<PointSource>) -> Result<Updates, WatchRefused> {
        self.network.board.watch(points)
    }

    fn unwatch(&self, points: &[PointId]) {
        self.network.board.unwatch(points);
    }

    fn read_now(
        &self,
        points: &[PointId],
        cause: Cause,
    ) -> Pending<'_, Result<Vec<Sample>, CallError>> {
        let points = points.to_vec();
        self.apart(|reader| async move { reader.read_now(&points, cause).await })
    }

    fn health(&self) -> NetworkHealth {
        self.network.board.health()
    }

    fn health_copy(&self) -> Arc<HealthCopy> {
        self.network.board.health_copy()
    }

    fn collection(&self, point: PointId) -> Option<CollectionState> {
        self.network.board.collection(point)
    }

    fn memory(&self) -> u64 {
        self.network.board.memory()
    }
}

impl<T: TransportPort + 'static> Reader<T> {
    /// Runs `call` in a task of its own from the first poll on, and ends it when the result is not
    /// wanted any more or the driver is stopped. The task is on the runtime of the driver, whoever polls:
    /// a caller whose runtime does nothing any more holds up nobody.
    ///
    /// A call holds its turn and the link, and while a request of it is under way also the stack's one
    /// place for a request to the device. The regular reads wait for the turn and the place, and a new
    /// driver for the port. Whoever made the call may poll it once and then keep it, so it must not be
    /// their polling that lets go of them.
    fn apart<V, F>(&self, call: impl FnOnce(Self) -> F) -> Pending<'static, Result<V, CallError>>
    where
        V: Send + 'static,
        F: Future<Output = Result<V, CallError>> + Send + 'static,
    {
        let mut end = self.network.end_of_calls();
        // A call that is made after the end finds out by itself what it cannot do.
        let is_running = !end.is_here();
        let (call, runtime) = (call(self.clone()), self.runtime.clone());
        let call = async move {
            tokio::select! {
                biased;
                () = end.came(), if is_running => Err(CallError::NotRunning),
                result = call => result,
            }
        };
        Box::pin(async move {
            let mut task = JoinSet::new();
            task.spawn_on(call, &runtime);
            match task.join_next().await {
                Some(Ok(result)) => result,
                // A defect of the driver shows where the call was made.
                Some(Err(error)) if error.is_panic() => resume_unwind(error.into_panic()),
                // The runtime is shutting down.
                Some(Err(_)) | None => Err(CallError::NotRunning),
            }
        })
    }

    /// What the caller gets of a call that ended at `ended` with nothing usable. When that is because
    /// another device answered, the board hears of it first.
    fn failed(&self, ended: Mark, why: Why) -> CallError {
        if let Why::WrongDevice { instance } = why {
            self.network.board.found_another(ended, instance);
        }
        why.into()
    }

    /// Waits for the turn of a call for `cause`, and gives the link that is open then. The link is
    /// not closed for a new one as long as the turn is kept. A call that `has_asked` something before had a
    /// link, so without one it is told that this failed, unless the driver was stopped.
    pub(super) async fn turn(
        &self,
        cause: Cause,
        has_asked: bool,
    ) -> Result<(Turn<'_>, Arc<Connection<T>>), CallError> {
        let turn = self.network.board.turns.one(cause).await;
        match self.network.connection() {
            Some(connection) => Ok((turn, connection)),
            None if has_asked && !self.network.is_ended() => Err(CallError::LinkFailed),
            None => Err(CallError::NotRunning),
        }
    }

    /// Waits until the device may be asked. That lasts for as long as the place is kept: until the board
    /// has heard what the answer says of the device.
    async fn place(&self) -> InLine {
        let place = self.network.board.line.stand(Wants::ToRead);
        place.turn().await;
        place
    }

    /// A scan asks everybody and not the device, so it has no place in the line before it.
    async fn scan(&self, scope: ScanScope, cause: Cause) -> Result<Vec<FoundDevice>, CallError> {
        let ScanScope::BacnetInstances(instances) = scope;
        let last = ObjectIdentifier::MAX_ADDRESSABLE_INSTANCE;
        if instances.is_empty() || *instances.end() > last {
            return Err(CallError::InvalidScope);
        }
        let (_turn, connection) = self.turn(cause, false).await?;
        let board = &self.network.board;
        let limits = &board.settings.limits;
        let question = Discover::local()
            .range(instances.clone())
            .wait(limits.scan_wait);
        let longest = limits.scan_wait.saturating_add(limits.longest_call);
        let call = board.begin(None, cause, Operation::Scan);
        let found = discover(board, &connection, &call, question, longest).await;
        let ended = board.clock.now();
        let found = match found {
            Ok(found) => found,
            Err((outcome, error)) => {
                call.end(ended, outcome, Vec::new());
                return Err(error);
            }
        };
        let is_ip = connection.client.low_level().transport().data_link() == Some(DataLink::Bip);
        let devices: Vec<_> = found
            .into_iter()
            // A station may answer a question that it was not asked.
            .filter(|found| instances.contains(&found.instance))
            .map(|found| FoundDevice {
                identity: Some(DeviceIdentity::Bacnet(found.instance)),
                address: station_address(found.address.mac(), is_ip),
                network: Some(found.address.network()).filter(|&network| network != 0),
                vendor: Some(found.entry.vendor_id),
                duplicate: found.duplicate,
            })
            .collect();
        let outcome = if devices.is_empty() {
            Outcome::NoAnswer
        } else {
            Outcome::Answered
        };
        call.end(ended, outcome, Vec::new());
        Ok(devices)
    }

    /// Reads `points` once, for the caller. Its samples move neither floor of the device's down marks, its
    /// last answer nor what was handed on, so they must reach no stream and no table unless whoever sends
    /// them raises that floor first, as the board's `read_back` does.
    async fn read_now(&self, points: &[PointId], cause: Cause) -> Result<Vec<Sample>, CallError> {
        let board = &self.network.board;
        let is_there = || {
            board
                .lost()
                .map_or(Ok(()), |lost| Err(CallError::DeviceLost(lost)))
        };
        let mut rest = board.targets_of(points).map_err(CallError::NotWatched)?;
        let mut samples = BTreeMap::new();
        while !rest.is_empty() {
            // Before the turn, so that it is refused at once, and after it, because another call may
            // have had it for long.
            is_there()?;
            let (_turn, connection) = self.turn(cause, !samples.is_empty()).await?;
            let _place = self.place().await;
            is_there()?;
            let Some(part) = connection.calls(&rest, MOST_POINTS).into_iter().next() else {
                break;
            };
            let call = board.begin(Some(board.settings.device), cause, Operation::ReadNow);
            let read = connection.read(board, call, &part).await;
            let read = read.map_err(|read| self.failed(read.ended, read.why))?;
            samples.extend(read.samples.into_iter().map(|one| (one.point, one)));
            rest.retain(|target| !samples.contains_key(&target.point));
        }
        Ok(points
            .iter()
            .filter_map(|point| samples.get(point).cloned())
            .collect())
    }

    async fn inventory(&self, device: DeviceId, cause: Cause) -> Result<Inventory, CallError> {
        let board = &self.network.board;
        if device != board.settings.device {
            return Err(CallError::UnknownDevice(device));
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "the limit of the calls to a device, on Tokio's clock"
        )]
        let deadline = Instant::now() + board.settings.limits.inventory_time;
        let facts = self.facts(deadline, cause).await?;
        let objects = self.objects(deadline, cause).await?;
        let most = objects.len().min(board.settings.limits.inventory_objects);
        let mut inventory = Inventory {
            device: facts,
            points: Vec::with_capacity(most),
            unread: Vec::new(),
            stopped: None,
        };
        let (mut read, mut at_once) = (0, most);
        while read < most && inventory.stopped.is_none() {
            let rest = &objects[read..most.min(read + at_once)];
            match self.page(deadline, rest, cause).await {
                Page::Read(points, stopped) => {
                    read += points.len();
                    inventory.points.extend(points);
                    inventory.stopped = stopped;
                }
                // It stays so for the objects after these, so that the device is not found slow again and
                // again.
                Page::TooLong { asked_for } if asked_for > 1 => at_once = asked_for / 2,
                Page::TooLong { .. } => {
                    inventory.unread.push(unread(objects[read]));
                    read += 1;
                }
            }
        }
        let rest = objects[read..].iter().copied().map(unread);
        inventory.unread.extend(rest);
        Ok(inventory)
    }

    /// What the device says of itself, after it said that it is the one meant.
    async fn facts(&self, deadline: Instant, cause: Cause) -> Result<DeviceFacts, CallError> {
        let board = &self.network.board;
        let identity = board.settings.identity;
        let wanted = FACTS.map(|property| PropertyRef::new(identity, property));
        let readings = match self.ask(deadline, cause, &wanted, false).await {
            Err(CallError::TookTooLong) => {
                let mut readings = Vec::new();
                for one in wanted {
                    readings.extend(self.ask(deadline, cause, &[one], true).await?);
                }
                readings
            }
            read => read?,
        };
        let longest = board.settings.limits.longest_text;
        let [name, vendor, model, firmware] =
            wanted.map(|property| text_of(reading_of(property, &readings), longest));
        Ok(DeviceFacts {
            name,
            vendor,
            model,
            firmware,
        })
    }

    /// Reads `wanted` with one place in the line, which it gives up after the longest time for a call.
    ///
    /// # Errors
    ///
    /// [`CallError::TookTooLong`] when that time or `deadline` comes first.
    async fn ask(
        &self,
        deadline: Instant,
        cause: Cause,
        wanted: &[PropertyRef],
        has_asked: bool,
    ) -> Result<Vec<Reading>, CallError> {
        let board = &self.network.board;
        let (_turn, connection) = in_time(deadline, self.turn(cause, has_asked)).await??;
        let _place = in_time(deadline, self.place()).await?;
        let call = board.begin(Some(board.settings.device), cause, Operation::Inventory);
        // A call that is cut off here is recorded as abandoned.
        let asked = connection.ask(&call, None, wanted.iter().copied());
        let read = in_time(self.one_call(deadline), asked).await?;
        let ended = board.mark();
        match read {
            Ok(readings) => {
                let problems = readings.iter().filter(|one| one.value.is_err()).count();
                call.end(ended.at, answered(problems), Vec::new());
                Ok(readings)
            }
            Err((why, _)) => {
                call.end(ended.at, why.outcome(), Vec::new());
                Err(self.failed(ended, why))
            }
        }
    }

    /// When a call that begins now gives up its place in the line: not after `deadline`, and not after the
    /// [longest time](super::Limits::longest_call) for one call. An order may stand behind it.
    #[expect(
        clippy::disallowed_methods,
        reason = "the limit of a call to a device, on Tokio's clock"
    )]
    fn one_call(&self, deadline: Instant) -> Instant {
        let longest = self.network.board.settings.limits.longest_call;
        deadline.min(Instant::now() + longest)
    }

    /// The device's list of its objects, without the Device object itself.
    ///
    /// Many devices cannot send the whole list in one answer, or not in the longest time for one call. It is
    /// then read element by element, which can take minutes. So each request has a place of its own in the line
    /// before the device.
    async fn objects(
        &self,
        deadline: Instant,
        cause: Cause,
    ) -> Result<Vec<ObjectIdentifier>, CallError> {
        let board = &self.network.board;
        let (_turn, connection) = in_time(deadline, self.turn(cause, true)).await??;
        let call = board.begin(Some(board.settings.device), cause, Operation::Inventory);
        let list = in_time(deadline, self.list(&connection, &call)).await?;
        let ended = board.clock.now();
        match list {
            Ok(mut objects) => {
                call.end(ended, Outcome::Answered, Vec::new());
                objects.retain(|object| *object != board.settings.identity);
                Ok(objects)
            }
            Err(error) => {
                call.end(ended, outcome_of_call(&error), Vec::new());
                Err(error)
            }
        }
    }

    /// The whole list, in one answer or element by element.
    async fn list(
        &self,
        connection: &Connection<T>,
        call: &Call<'_>,
    ) -> Result<Vec<ObjectIdentifier>, CallError> {
        let is_object = |value| match value {
            PropertyValue::ObjectIdentifier(object) => Some(object),
            _ => None,
        };
        let whole = match self.element(connection, call, None).await? {
            Ok(PropertyValue::List(objects)) => {
                return Ok(objects.into_iter().filter_map(is_object).collect());
            }
            Ok(one) => return Ok(is_object(one).into_iter().collect()),
            Err(why) => why,
        };
        // Element 0 is the number of the others. A device that does not give that either has said why with the list.
        let count = match self.element(connection, call, Some(0)).await {
            Ok(Ok(PropertyValue::Unsigned(count))) => count,
            Err(error @ (CallError::LinkFailed | CallError::WrongDevice)) => return Err(error),
            _ => return Err(whole),
        };
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        if count > MAX_OBJECTS {
            return Err(CallError::Unreadable);
        }
        let mut objects = Vec::new();
        for index in 1..=count {
            let element = self.element(connection, call, Some(index)).await??;
            objects.extend(is_object(element));
        }
        Ok(objects)
    }

    /// The list of objects or one element of it, in one request with a place of its own in the line, which it
    /// gives up after the [longest time](super::Limits::longest_call) for one call: an order may stand behind it.
    /// The inner error is what the device said instead, or [`CallError::TookTooLong`] when that time was over.
    async fn element(
        &self,
        connection: &Connection<T>,
        call: &Call<'_>,
        index: Option<u32>,
    ) -> Result<Result<PropertyValue, CallError>, CallError> {
        let board = &self.network.board;
        let identity = board.settings.identity;
        let list = PropertyRef {
            index,
            ..PropertyRef::new(identity, PropertyIdentifier::OBJECT_LIST)
        };
        let _place = self.place().await;
        let longest = board.settings.limits.longest_call;
        // A device may send the whole list in many parts, each of them in time.
        let Ok(read) = timeout(longest, connection.one(call, list)).await else {
            return Ok(Err(CallError::TookTooLong));
        };
        match read.map_err(|(why, _)| why)?.value {
            Ok(value) => Ok(value.decode().map_err(|_| CallError::Unreadable)),
            // The list is a property of the Device object, which only another device does not know.
            Err(PropertyError::Remote(error)) if is_unknown_object(error) => {
                board.found_another(board.mark(), None);
                Err(CallError::WrongDevice)
            }
            Err(PropertyError::Remote(error)) => Ok(Err(Why::refused(error).into())),
            Err(_) => Ok(Err(CallError::Unreadable)),
        }
    }

    /// The records of the first of `objects`, as many as fit in one request.
    ///
    /// A device that cannot answer that request may be asked for each property of each object by itself,
    /// which can take a minute. So it ends after the longest time for one call, with nothing.
    async fn page(&self, deadline: Instant, objects: &[ObjectIdentifier], cause: Cause) -> Page {
        let board = &self.network.board;
        let (_turn, connection) = match in_time(deadline, self.turn(cause, true)).await {
            Ok(Ok(turn)) => turn,
            Ok(Err(error)) | Err(error) => return Page::Read(Vec::new(), Some(error)),
        };
        let _place = match in_time(deadline, self.place()).await {
            Ok(place) => place,
            Err(error) => return Page::Read(Vec::new(), Some(error)),
        };
        let options = InventoryOptions::new();
        let device = &connection.device;
        let batch = device
            .point_batch(objects, &options)
            .clamp(1, objects.len());
        let asked_for = batch;
        let batch = objects[..batch].iter().copied();
        let call = board.begin(Some(board.settings.device), cause, Operation::Inventory);
        let read = connection.charge(&call, device.point_records(batch, &options));
        let until = self.one_call(deadline);
        let read = match in_time(until, read).await {
            Ok(read) => read,
            Err(_) if until < deadline => return Page::TooLong { asked_for },
            Err(error) => return Page::Read(Vec::new(), Some(error)),
        };
        let ended = board.clock.now();
        let (records, stopped) = match read {
            Ok(read) => (read.points, read.stopped),
            Err(error) => (Vec::new(), Some(error)),
        };
        let longest = board.settings.limits.longest_text;
        let points: Vec<_> = records
            .into_iter()
            .map(|record| found_point(record, longest))
            .collect();
        // A page without a record and without a reason would be asked for without end.
        let why = match stopped {
            Some(error) => Some(connection.why(&error).await),
            None => points.is_empty().then_some(Why::NoAnswer),
        };
        let problems = points.iter().filter(|point| !point.problems.is_empty());
        let outcome = why.map_or_else(|| answered(problems.count()), Why::outcome);
        call.end(ended, outcome, Vec::new());
        Page::Read(points, why.map(CallError::from))
    }
}

/// A part of an inventory that was read with one place in the line.
enum Page {
    /// What was read, and why there is no more if there is not.
    Read(Vec<FoundPoint>, Option<CallError>),
    /// So many objects took longer than one call may. Nothing of them is known.
    TooLong { asked_for: usize },
}

/// What `part` gives, unless `deadline` comes first. The part is dropped then.
async fn in_time<F: Future>(deadline: Instant, part: F) -> Result<F::Output, CallError> {
    let part = timeout_at(deadline, part).await;
    part.map_err(|_| CallError::TookTooLong)
}

fn unread(object: ObjectIdentifier) -> UnreadObject {
    UnreadObject {
        address: present_value(object),
    }
}

fn present_value(object: ObjectIdentifier) -> PointAddress {
    let object_type = u16::try_from(object.object_type().to_raw()).unwrap_or(u16::MAX);
    PointAddress::present_value(object_type, object.instance_number())
}

fn found_point(record: PointRecord, longest_text: usize) -> FoundPoint {
    let text = |raw: Option<String>| raw.map(|raw| DeviceText::new(&raw, longest_text));
    let priority_array = PropertyIdentifier::PRIORITY_ARRAY;
    let would_not_say = record
        .problems
        .iter()
        .any(|problem| problem.property == priority_array);
    FoundPoint {
        address: present_value(record.object),
        name: text(record.name),
        description: text(record.description),
        unit: record.units.map(|unit| DeviceUnit::Bacnet(unit.to_raw())),
        states: record.number_of_states,
        commandable: (record.commandable || !would_not_say).then_some(record.commandable),
        problems: record
            .problems
            .iter()
            .map(|problem| PropertyProblem {
                property: problem.property.to_raw(),
                problem: problem_of(&problem.error),
            })
            .collect(),
    }
}

/// The text that a property holds, or why there is none.
fn text_of(reading: Option<&Reading>, longest: usize) -> Result<DeviceText, ReadProblem> {
    let reading = reading.ok_or(ReadProblem::LeftOut)?;
    let value = reading.value.as_ref().map_err(problem_of)?;
    let found = "something other than text";
    let text = value.as_str().ok_or(ReadProblem::WrongType { found })?;
    Ok(DeviceText::new(text, longest))
}

pub(super) struct Diagnoser<T: TransportPort + 'static>(pub(super) Arc<Network<T>>);

impl<T: TransportPort + 'static> DiagnoseHalf for Diagnoser<T> {
    fn exchanges(&self, after: Option<ExchangeId>, at_most: usize) -> ExchangePage {
        self.0.board.log.page(after, at_most)
    }

    fn run_tool(
        &self,
        _tool: &str,
        _principal: Principal,
    ) -> Pending<'_, Result<ToolReport, NotOffered>> {
        not_offered("run_tool")
    }

    fn tap(&self, _principal: Principal) -> Result<FrameTap, NotOffered> {
        Err(NotOffered { call: "tap" })
    }
}

fn not_offered<V: Send + 'static>(call: &'static str) -> Pending<'static, Result<V, NotOffered>> {
    Box::pin(std::future::ready(Err(NotOffered { call })))
}
