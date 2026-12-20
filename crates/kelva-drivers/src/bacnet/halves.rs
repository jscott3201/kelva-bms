//! The halves of the BACnet driver.

use std::collections::BTreeMap;
use std::panic::resume_unwind;
use std::sync::Arc;

use bacnet_ops::{Discover, InventoryOptions, PointRecord, PropertyRef, Reading};
use bacnet_transport::port::TransportPort;
use bacnet_types::data_link::DataLink;
use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::primitives::ObjectIdentifier;
use kelva_base::clock::Moment;
use kelva_base::id::{DeviceId, PointId};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};

use super::board::Turn;
use super::connection::{Connection, MOST_POINTS, Why, answered};
use super::network::Network;
use super::settings::station_address;
use super::values::{Identity, identity_of, is_unknown_object, problem_of, reading_of};
use crate::contract::{
    CallError, Cause, CollectionState, DeviceFacts, DeviceIdentity, DeviceText, DeviceUnit,
    DiagnoseHalf, ExchangeId, ExchangePage, FoundDevice, FoundPoint, FrameTap, Inventory,
    NetworkHealth, NotOffered, Operation, Outcome, Pending, PointAddress, PointSource, Principal,
    PropertyProblem, ReadHalf, ReadProblem, ReleaseOrder, Sample, ScanScope, ToolReport,
    UnreadObject, Updates, Value, WatchRefused, WriteBlocked, WriteHalf, WriteOrder, WriteOutcome,
};

/// What an inventory asks the device about itself.
const FACTS: [PropertyIdentifier; 4] = [
    PropertyIdentifier::OBJECT_NAME,
    PropertyIdentifier::VENDOR_NAME,
    PropertyIdentifier::MODEL_NAME,
    PropertyIdentifier::FIRMWARE_REVISION,
];

pub(super) struct Reader<T: TransportPort + 'static>(pub(super) Arc<Network<T>>);

impl<T: TransportPort + 'static> Clone for Reader<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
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
        self.0.board.watch(points)
    }

    fn unwatch(&self, points: &[PointId]) {
        self.0.board.unwatch(points);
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
        self.0.board.health()
    }

    fn collection(&self, point: PointId) -> Option<CollectionState> {
        self.0.board.collection(point)
    }
}

impl<T: TransportPort + 'static> Reader<T> {
    /// Runs `call` in a task of its own from the first poll on, and ends it when the result is not
    /// wanted any more or the driver is stopped.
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
        let mut end = self.0.end_of_calls();
        let call = call(self.clone());
        let call = async move {
            tokio::select! {
                biased;
                _ = end.changed() => Err(CallError::NotRunning),
                result = call => result,
            }
        };
        Box::pin(async move {
            let mut task = JoinSet::new();
            task.spawn(call);
            match task.join_next().await {
                Some(Ok(result)) => result,
                // A defect of the driver shows where the call was made.
                Some(Err(error)) if error.is_panic() => resume_unwind(error.into_panic()),
                // The runtime is shutting down.
                Some(Err(_)) | None => Err(CallError::NotRunning),
            }
        })
    }

    /// What the caller gets of a call that ended at `at` with nothing usable. When that is because
    /// another device answered, the board hears of it first.
    fn failed(&self, at: Moment, why: Why) -> CallError {
        if let Why::WrongDevice { instance } = why {
            self.0.board.found_another(at, instance);
        }
        why.into()
    }

    /// Waits for the turn of a call for `cause`, and gives the link that is open then. The link is
    /// not closed for a new one as long as the turn is kept.
    async fn turn(&self, cause: Cause) -> Result<(Turn<'_>, Arc<Connection<T>>), CallError> {
        let turn = self.0.board.turns.one(cause).await;
        let connection = self.0.connection().ok_or(CallError::NotRunning)?;
        Ok((turn, connection))
    }

    async fn scan(&self, scope: ScanScope, cause: Cause) -> Result<Vec<FoundDevice>, CallError> {
        let ScanScope::BacnetInstances(instances) = scope;
        let last = ObjectIdentifier::MAX_ADDRESSABLE_INSTANCE;
        if instances.is_empty() || *instances.end() > last {
            return Err(CallError::InvalidScope);
        }
        let (_turn, connection) = self.turn(cause).await?;
        let board = &self.0.board;
        let question = Discover::local()
            .range(instances.clone())
            .wait(board.settings.limits.scan_wait);
        let call = board.begin(None, cause, Operation::Scan);
        let found = call.charge(connection.client.discover(question)).await;
        let ended = board.clock.now();
        let found = found.map_err(|error| {
            let why = Why::of(&error);
            (why.outcome(), CallError::from(why))
        });
        let found = match found {
            Ok(found) => found,
            Err((outcome, error)) => {
                call.end(ended, outcome, Vec::new());
                return Err(error);
            }
        };
        let configured = &board.settings;
        let another = found.iter().find(|found| {
            found.address == configured.address
                && found.instance != configured.identity.instance_number()
        });
        if let Some(another) = another {
            board.found_another(ended, Some(another.instance));
        }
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

    async fn read_now(&self, points: &[PointId], cause: Cause) -> Result<Vec<Sample>, CallError> {
        let board = &self.0.board;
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
            let (_turn, connection) = self.turn(cause).await?;
            is_there()?;
            let Some(part) = connection.calls(&rest, MOST_POINTS).into_iter().next() else {
                break;
            };
            let call = board.begin(Some(board.settings.device), cause, Operation::ReadNow);
            let read = connection.read(board, call, &part).await;
            let read = read.map_err(|read| self.failed(read.at, read.why))?;
            samples.extend(read.samples.into_iter().map(|one| (one.point, one)));
            rest.retain(|target| !samples.contains_key(&target.point));
        }
        Ok(points
            .iter()
            .filter_map(|point| samples.get(point).cloned())
            .collect())
    }

    async fn inventory(&self, device: DeviceId, cause: Cause) -> Result<Inventory, CallError> {
        let board = &self.0.board;
        if device != board.settings.device {
            return Err(CallError::UnknownDevice(device));
        }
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
        let mut read = 0;
        while read < most && inventory.stopped.is_none() {
            let rest = &objects[read..most];
            let (points, stopped) = self.page(deadline, rest, cause).await;
            read += points.len();
            inventory.points.extend(points);
            inventory.stopped = stopped;
        }
        inventory.unread = objects[read..].iter().copied().map(unread).collect();
        Ok(inventory)
    }

    /// What the device says of itself, after it said that it is the one meant.
    async fn facts(&self, deadline: Instant, cause: Cause) -> Result<DeviceFacts, CallError> {
        let board = &self.0.board;
        let identity = board.settings.identity;
        let about = |property| PropertyRef::new(identity, property);
        let name = about(PropertyIdentifier::OBJECT_IDENTIFIER);
        let wanted = std::iter::once(name).chain(FACTS.map(about));
        let (_turn, connection) = in_time(deadline, self.turn(cause)).await??;
        let call = board.begin(Some(board.settings.device), cause, Operation::Inventory);
        // A call that is cut off here is recorded as abandoned.
        let read = in_time(deadline, call.charge(connection.device.read_many(wanted))).await?;
        let ended = board.clock.now();
        let readings = match read {
            Ok(read) => read.stopped.map_or(Ok(read.readings), Err),
            Err(error) => Err(error),
        };
        let readings = match readings {
            Ok(readings) => match identity_of(identity, &readings) {
                Identity::Confirmed => Ok(readings),
                Identity::Another { instance } => Err(Why::WrongDevice { instance }),
                Identity::Unclear => Err(Why::Unreadable),
                Identity::Withheld(error) => Err(Why::refused(error)),
            },
            Err(error) => Err(connection.why(&error).await),
        };
        let readings = match readings {
            Ok(readings) => readings,
            Err(why) => {
                call.end(ended, why.outcome(), Vec::new());
                return Err(self.failed(ended, why));
            }
        };
        let longest = board.settings.limits.longest_text;
        let [name, vendor, model, firmware] =
            FACTS.map(|property| text_of(reading_of(about(property), &readings), longest));
        let facts = [&name, &vendor, &model, &firmware];
        let problems = facts.iter().filter(|fact| fact.is_err()).count();
        call.end(ended, answered(problems), Vec::new());
        Ok(DeviceFacts {
            name,
            vendor,
            model,
            firmware,
        })
    }

    /// The device's list of its objects, without the Device object itself.
    async fn objects(
        &self,
        deadline: Instant,
        cause: Cause,
    ) -> Result<Vec<ObjectIdentifier>, CallError> {
        let board = &self.0.board;
        let (_turn, connection) = in_time(deadline, self.turn(cause)).await??;
        let call = board.begin(Some(board.settings.device), cause, Operation::Inventory);
        let list = call.charge(connection.device.list_objects_whole());
        let list = in_time(deadline, list).await?;
        let ended = board.clock.now();
        match list {
            Ok(mut objects) => {
                call.end(ended, Outcome::Answered, Vec::new());
                objects.retain(|object| *object != board.settings.identity);
                Ok(objects)
            }
            Err(error) => {
                // The list is a property of the Device object, which only another device does not know.
                let why = if error.remote().is_some_and(is_unknown_object) {
                    Why::WrongDevice { instance: None }
                } else {
                    connection.why(&error).await
                };
                call.end(ended, why.outcome(), Vec::new());
                Err(self.failed(ended, why))
            }
        }
    }

    /// The records of the first of `objects`, as many as fit in one request, and why there are fewer
    /// if there are.
    async fn page(
        &self,
        deadline: Instant,
        objects: &[ObjectIdentifier],
        cause: Cause,
    ) -> (Vec<FoundPoint>, Option<CallError>) {
        let board = &self.0.board;
        let (_turn, connection) = match in_time(deadline, self.turn(cause)).await {
            Ok(Ok(turn)) => turn,
            Ok(Err(error)) | Err(error) => return (Vec::new(), Some(error)),
        };
        let options = InventoryOptions::new();
        let device = &connection.device;
        let batch = device
            .point_batch(objects, &options)
            .clamp(1, objects.len());
        let batch = objects[..batch].iter().copied();
        let call = board.begin(Some(board.settings.device), cause, Operation::Inventory);
        let read = call.charge(device.point_records(batch, &options));
        let read = match in_time(deadline, read).await {
            Ok(read) => read,
            Err(error) => return (Vec::new(), Some(error)),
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
        (points, why.map(CallError::from))
    }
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

/// The write half, which writes nothing yet (AIO-71).
pub(super) struct Writer<T: TransportPort + 'static>(pub(super) Arc<Network<T>>);

impl<T: TransportPort + 'static> WriteHalf for Writer<T> {
    fn may_write(&self, device: DeviceId) -> Result<(), WriteBlocked> {
        self.0.board.may_write(device)
    }

    fn apply(&self, _order: WriteOrder) -> Pending<'_, Result<WriteOutcome, NotOffered>> {
        not_offered("apply")
    }

    fn release(&self, _order: ReleaseOrder) -> Pending<'_, Result<WriteOutcome, NotOffered>> {
        not_offered("release")
    }

    fn inspect(&self, _point: PointId) -> Pending<'_, Result<Vec<(u8, Value)>, NotOffered>> {
        not_offered("inspect")
    }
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
