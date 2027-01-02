//! What the node writes into the [journal](kelva_base::journal) of itself: that it started, what became of its parts, and
//! that it stopped. And what it tells of the networks and the devices.
//!
//! Each entry is by the service [`NodeService::Node`], and about it. The two kinds of the networks and the devices are not.
//!
//! `node.process.started` is stored in the change that counts the start, so there is no start without it. It says
//! [how the run before ended](RunBefore).
//!
//! `node.process.stopped` is the last thing that the node writes. It is there whenever the node came to its own end,
//! also when a start failed after it was counted. So a start that has none was killed, lost its power, ended its process
//! because it [could not go on](super::CoreFault), or its stop could not store it: the store refused it when it was asked
//! or did not answer before the [step was given up](super::specs), or a panic had ended the thread that [has the
//! journal](super::entries). Or it never learned that it was counted: the store took the start and could not say so in time.
//! A part that was given up may write until the process ends, and then its entry comes after this one.
//!
//! `node.part.changed` is a change of the [state](kelva_base::supervision::ChildState) of a part that belongs to no
//! ordinary start or stop. It is [stored](super::entries) a moment after the change and has the time of the change. One
//! that comes in place of an entry that was held back or refused has the time when it was made.
//!
//! `node.clock.stepped` and `node.clock.trust_changed` tell of [the clock](super::timekeeping), and are stored in the same
//! way, one a minute of each at most. The first look of a boot always has an entry. Its place among the entries of the start
//! is not fixed, because another thread stores it. The last look of a node that is stopped in order is the exception to the
//! minute: it has an entry of the trust at once when the clock is synchronised or when the journal misses a change, because
//! the next process goes on from there.
//!
//! `node.zone_data.changed` tells of the [zone data](super::zone_data) that the node uses. It is stored in the change that
//! counts the start too, when the newest entry of the kind does not have the same.
//!
//! `node.file_authority.changed` tells that the node file says something else of the [allow list, the level table or the
//! commands per minute](super::file_authority). The start stores it once it has published the site, and does not go on without
//! it.
//!
//! `runtime.scan.overran` tells of the frames that a scan thread has lost. The kind is one [of the
//! runtime](kelva_runtime::journal), and the entry is stored in the same way.
//!
//! `runtime.snapshots.refused` tells that another version of the engine wrote the last states of the fault rules, so that no
//! rule can go on from them. That kind is one of the runtime too. The start that finds them stores it right after it was
//! counted, and goes on when the store does not take it.
//!
//! `node.network.health_changed` and `node.device.health_changed` tell that a network or a device is in [trouble, or no
//! longer](super::told). They are by the service [`NodeService::HealthEvents`], and about the network or the device.
//!
//! None holds a text from outside, with five exceptions, and each has a bound. Why a part ended can quote a device, and that
//! is in the log.
//!
//! - The name of the site's time zone comes from the node file or from the head of the store. The zone data has it, and it
//!   has 64 characters at most.
//! - The release of the zone data can come from a file of the operating system: four digits and one or two letters. The one
//!   before it was read from the store, where anybody can have written it: 16 letters and digits at most.
//! - The `engine_version` of the refused snapshots was read from the store too. Only one that looks like a version gets into
//!   the entry: it has 64 characters at most, and they are letters, digits, dots, hyphens and plus signs.
//! - The last error of a device can quote that device, and the last failure of a network what the operating system said. Each
//!   is [cleaned](kelva_points::text::FieldText) and has 256 bytes at most.
//!
//! The design is the data schema note, `docs/design/data-and-service-patterns.md` (AIO-446), "The start and the stop
//! of the node".

use std::error::Error;
use std::fmt;
use std::time::UNIX_EPOCH;

use kelva_base::clock::trust::ClockTrust;
use kelva_base::clock::{BootId, Clock};
use kelva_base::id::{Id, Kind, ServiceId};
use kelva_base::journal::{
    Act, Actor, Body, Entry, EntryKind, IDENTITY_SHAPE, NodeService, NotAStart, NotAnEntry,
    NotAppended, Place, SERVICE_SHAPE, SHAPE, SUBJECT_SHAPE, Stamp, Stamps, Subject, Who, append,
    append_late, journal_id, journal_kinds, newest,
};
use kelva_base::store::start::{self, NotRaised};
use kelva_base::store::{Store, StoreError, Writer};
use kelva_runtime::rule::engine_version;
use serde::Serialize;

use super::file_authority::FileAuthorityChanged;
use super::supervisor::Change;
use super::timekeeping::entries::{ClockStepped, ClockTrustChanged};
use super::told::entries::{DeviceHealthChanged, NetworkHealthChanged};
use super::zone_data::ZoneDataChanged;
use super::{ClaimsLeft, Part, StartFailed, StepEnd};

journal_kinds! {
    Started = "node.process.started";
    ClockStepped = "node.clock.stepped";
    ClockTrustChanged = "node.clock.trust_changed";
    DeviceHealthChanged = "node.device.health_changed";
    FileAuthorityChanged = "node.file_authority.changed";
    NetworkHealthChanged = "node.network.health_changed";
    PartChanged = "node.part.changed";
    Stopped = "node.process.stopped";
    ZoneDataChanged = "node.zone_data.changed";
}

/// The kind of the entry with which each start begins.
pub(super) const START: EntryKind = Started::KIND;

/// What a start that was counted needs for its later entries.
pub(super) struct Journal {
    /// Open from the start on, so that the stop makes no table that somebody took away.
    pub(super) writer: Writer,
    stamps: Stamps,
    by: ServiceId,
    recorder: ServiceId,
    node_file: ServiceId,
    health_events: ServiceId,
    began: u64,
}

impl Journal {
    /// Counts this start and writes the entry of it, in one change. Gives the number of the start, which is higher
    /// than that of every start before it. A journal without an id gets one in the same change, and so does each
    /// [service of the node](NodeService::ALL). `zone_data` is stored in it too, when there is one.
    ///
    /// The number is this start's only once it is stored: without that the next start could get the same one.
    pub(super) fn start(
        store: &Store,
        clock: Clock,
        trust: ClockTrust,
        boot: BootId,
        zone_data: Option<ZoneDataChanged>,
    ) -> Result<(u64, Self), StartFailed> {
        let writer = store.writer(&[
            start::SHAPE,
            SHAPE,
            SUBJECT_SHAPE,
            SERVICE_SHAPE,
            IDENTITY_SHAPE,
        ]);
        let mut writer = writer.map_err(StartFailed::Store)?;
        let fresh = NodeService::ALL.map(|service| (service, fresh_id(&clock)));
        let journal = fresh_id(&clock);
        let counted = writer.change(|change| {
            let start = start::raise(change)?;
            journal_id(change, journal.ok_or(NotCounted::NoId)?)?;
            let (mut by, mut recorder, mut node_file, mut health_events) = (None, None, None, None);
            for (service, fresh) in fresh {
                let id = service.id(change, fresh.ok_or(NotCounted::NoId)?)?;
                match service {
                    NodeService::Node => by = Some(id),
                    NodeService::EventRecorder => recorder = Some(id),
                    NodeService::NodeFile => node_file = Some(id),
                    NodeService::HealthEvents => health_events = Some(id),
                }
            }
            let by = by.ok_or(NotCounted::NoId)?;
            let recorder = recorder.ok_or(NotCounted::NoId)?;
            let node_file = node_file.ok_or(NotCounted::NoId)?;
            let health_events = health_events.ok_or(NotCounted::NoId)?;
            let stamps = Stamps::new(clock, trust, boot, Some(start))?;
            let started = Started {
                node_version: env!("CARGO_PKG_VERSION"),
                engine_version: engine_version(),
                run_before: RunBefore::of(
                    start,
                    newest(change, Started::KIND.name())?,
                    newest(change, Stopped::KIND.name())?,
                ),
            };
            let began = append(change, &entry(stamps.now(), by, started)?)?;
            if let Some(zone_data) = zone_data {
                append(change, &entry(stamps.now(), by, zone_data)?)?;
            }
            Ok((
                start,
                stamps,
                [by, recorder, node_file, health_events],
                began,
            ))
        });
        let (start, stamps, [by, recorder, node_file, health_events], began) =
            counted.map_err(StartFailed::NotCounted)?;
        let journal = Self {
            writer,
            stamps,
            by,
            recorder,
            node_file,
            health_events,
            began,
        };
        Ok((start, journal))
    }

    /// The stamps of this start, for a change that is stored later.
    pub(super) fn stamps(&self) -> Stamps {
        self.stamps.clone()
    }

    /// The node itself, for an entry of what it has stored.
    pub(super) fn node(&self) -> Actor {
        node(self.by)
    }

    /// The same, for an [entry of the node about itself](entry).
    pub(super) const fn service(&self) -> ServiceId {
        self.by
    }

    /// The one who writes the entries of the fault events.
    pub(super) fn recorder(&self) -> ServiceId {
        self.recorder
    }

    /// The one who changes the site for the node file.
    pub(super) const fn node_file(&self) -> ServiceId {
        self.node_file
    }

    /// The one who writes the entries of the health of the networks and the devices.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the service that writes them comes with the next pull request"
        )
    )]
    pub(super) const fn health_events(&self) -> ServiceId {
        self.health_events
    }

    /// The number of the entry with which this start began. Every fault event of this start has a higher one.
    pub(super) const fn began(&self) -> u64 {
        self.began
    }

    /// Writes an entry of the node about itself, of what was at `stamp`. It tries once.
    ///
    /// The error says why it is not stored, or that nobody knows whether it is.
    pub(super) fn write(
        &mut self,
        stamp: Stamp,
        is_late: bool,
        body: impl Body,
    ) -> Result<(), String> {
        let entry = entry(stamp, self.by, body).map_err(|error| error.to_string())?;
        let written = self.writer.change(|change| match is_late {
            true => append_late(change, &entry),
            false => append(change, &entry),
        });
        written.map(drop).map_err(|error| error.to_string())
    }

    /// Writes the entry of the stop, and lets go of the store. It tries once: the next start sees that there is none. That
    /// try [asks the store itself](Writer::pass_over_the_pause), also right after the disk has failed.
    ///
    /// The error says why it is not stored, or that nobody knows whether it is.
    pub(super) fn stop(mut self, stopped: Stopped) -> Result<(), String> {
        self.writer.pass_over_the_pause();
        self.write(self.stamps.now(), false, stopped)
    }
}

/// An id for what this site may have none for yet.
pub(crate) fn fresh_id<K: Kind>(clock: &Clock) -> Option<Id<K>> {
    let mut random = [0; 10];
    getrandom::fill(&mut random).ok()?;
    // A clock that was never set may be before the first time that an id can hold.
    let id = Id::mint(clock.now().civil(), random);
    id.or_else(|_| Id::mint(UNIX_EPOCH, random)).ok()
}

/// The node itself, whose service has this id.
fn node(id: ServiceId) -> Actor {
    let service = NodeService::Node;
    Who::Service { service, id }.into()
}

/// The entry of what the node itself did.
pub(super) fn entry(stamp: Stamp, by: ServiceId, body: impl Body) -> Result<Entry, NotAnEntry> {
    Entry::of(Act {
        stamp,
        source: None,
        operation: None,
        actor: node(by),
        subject: Subject::of(by),
        others: Vec::new(),
        outcome: None,
        body,
    })
}

/// The node started. The entry is stored with the number of the start, so there is one for each start.
#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct Started {
    /// The version of the node.
    node_version: &'static str,
    /// The version of the engine that runs the rules.
    engine_version: String,
    /// How the run of the start before this one ended, as far as the journal can say.
    run_before: RunBefore,
}

/// How the run of the start before this one ended, as far as the journal can say.
#[derive(Serialize)]
#[serde(tag = "ended", rename_all = "snake_case")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
enum RunBefore {
    /// No start was counted before.
    FirstStart,
    /// It came to its own end.
    Stopped {
        /// The number of the entry that says so.
        entry: u64,
    },
    /// It has started and has not said that it stopped.
    WithoutNotice,
    /// It has no entry of its start, because it was counted before the store had a journal. Or somebody took the counted
    /// starts away and the numbers began again, so the entries that are there may be those of another run.
    NotKnown,
}

impl RunBefore {
    /// How the run before `start` ended, by the newest entry of a start and that of a stop. `start` itself has none
    /// yet.
    ///
    /// Nothing in the store tells that somebody put it back from a copy. Then this says how the last run looked in the
    /// copy: in the copy of a store whose node was running it has no stop, and is told as ended without notice, although
    /// it went on.
    fn of(start: u64, started: Option<Place>, stopped: Option<Place>) -> Self {
        let before = start.checked_sub(1);
        if before == Some(0) {
            return match (started, stopped) {
                (None, None) => Self::FirstStart,
                _ => Self::NotKnown,
            };
        }
        // An entry of an earlier start says nothing of the one before this.
        let of_it = |place: &Place| place.start == before;
        match (started.filter(of_it), stopped.filter(of_it)) {
            (None, _) => Self::NotKnown,
            // A stop from before that start is one of another run with the same number.
            (Some(started), Some(stopped)) if stopped.sequence > started.sequence => {
                Self::Stopped {
                    entry: stopped.sequence,
                }
            }
            (Some(_), _) => Self::WithoutNotice,
        }
    }
}

/// The state of a part of the node changed, and that belongs to no ordinary start or stop. The entry has the time of the
/// change, or the time when it was made in place of one that was held back or refused.
//
// Every field is a number or a word of ours, and there is no list, so it always fits.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(super) struct PartChanged {
    /// The part.
    #[cfg_attr(test, schemars(extend("enum" = tests::parts())))]
    part: &'static str,
    /// The state that the entry of this part before this one has. For the first one, the state before its first change.
    #[cfg_attr(test, schemars(extend("enum" = tests::states())))]
    before: &'static str,
    /// The state that the part has now.
    #[cfg_attr(test, schemars(extend("enum" = tests::states())))]
    after: &'static str,
    /// Why the state changed.
    #[cfg_attr(test, schemars(extend("enum" = tests::causes())))]
    cause: &'static str,
    /// How many changes of this part since its entry before this one have waited for an entry: because the part keeps
    /// changing or failing, or because the store refused the entry that was to have them. The one that this entry tells of
    /// counts too when it has.
    ///
    /// One that has its entry at once never counts itself, also when the store refused that entry. A park has it at once,
    /// and so has an end without being asked or because the part held the store. Only a part that is never parked can have
    /// that later: when it keeps failing, or when an entry of it is still on its way. For an hour after the disk has held a
    /// part up, every failure that counts toward the limit of the part has its entry at once too, and so has the first time
    /// that the disk holds it up while such a failure waits.
    ///
    /// Nobody may know whether an entry was stored, and then it counts as refused. If it was stored after all, the next
    /// one of the part has the same state before and counts its changes again.
    held_back: u64,
    /// How many entries of any part before this one, and after the last one that is stored, the journal misses. It
    /// counts the tries, of which one change can have many. What they were to tell of is in the changes held back of the
    /// next entry of their part, so do not add the two.
    not_stored_before: u64,
}

impl PartChanged {
    pub(super) fn of(change: Change, held_back: u64, not_stored_before: u64) -> Self {
        Self {
            part: change.part.code(),
            before: change.before.code(),
            after: change.after.code(),
            cause: change.cause.code(),
            held_back,
            not_stored_before,
        }
    }
}

/// The node came to its own end. This is the last entry of its start, but for one that a part which was given up writes
/// before the process ends.
//
// Every field is bounded and there is no list, so it always fits.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(super) struct Stopped {
    /// Why it stopped: somebody asked for it, a part ended without being asked, or the node did not start because of a
    /// part.
    cause: Why,
    /// The part that the cause is about. It is null when somebody asked.
    #[cfg_attr(test, schemars(extend("enum" = tests::a_part_or_none())))]
    part: Option<&'static str>,
    /// Whether each part did not stop in time and was given up.
    given_up: GivenUp,
    /// How many claims may still have their values on the equipment, those that could not be read included.
    claims_left: Count,
    /// How many claims the store has in another state than they are in.
    ends_not_stored: Count,
    /// How many entries of this start before this one the journal misses: of the parts, of the scan threads, of the steps of
    /// the clock and of the trust in it. It counts the tries, of which one change can have many. One counts when it was not
    /// stored and no entry that was made after it and is stored has told of it. It is 0 when none is missing. It can be too
    /// high and never too low, because one of which nobody knows whether it is stored counts.
    ///
    /// It does not count what never had an entry: a change that was held back, and what a look at the clock has found that
    /// the node could not take over at the stop. Nor does it count `runtime.snapshots.refused`, which a start writes once by
    /// itself. The log tells of each of these.
    pub(super) not_stored_before: u64,
}

impl Stopped {
    /// What there is to say after these `steps`. `claims` is `None` when nobody knows how they stand. How many entries the
    /// journal misses is known only when nothing waits for the store any more, and is put in [there](super::entries).
    pub(super) fn of(cause: Cause, steps: &[(Part, StepEnd)], claims: Option<&ClaimsLeft>) -> Self {
        let (cause, part) = match cause {
            Cause::Asked => (Why::Asked, None),
            Cause::PartEnded(part) => (Why::PartEnded, Some(part.code())),
            Cause::StartFailed(part) => (Why::StartFailed, Some(part.code())),
        };
        Self {
            cause,
            part,
            given_up: GivenUp::of(steps),
            claims_left: Count::of(claims.map(ClaimsLeft::on_the_equipment)),
            ends_not_stored: Count::of(claims.map(ClaimsLeft::not_recorded)),
            not_stored_before: 0,
        }
    }
}

/// The words for [why the node stopped](Cause).
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(schemars::JsonSchema), schemars(inline))]
enum Why {
    Asked,
    PartEnded,
    StartFailed,
}

/// Why the node stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cause {
    /// Somebody asked for it, also during the start.
    Asked,
    /// This part ended without being asked.
    PartEnded(Part),
    /// It did not start, because of this part.
    StartFailed(Part),
}

impl From<&StartFailed> for Cause {
    fn from(why: &StartFailed) -> Self {
        Self::StartFailed(match why {
            StartFailed::Asked => return Self::Asked,
            // The first ones, and most of the last, come before the start has an entry.
            StartFailed::Supervisor(_)
            | StartFailed::Lock(_)
            | StartFailed::Store(_)
            | StartFailed::NotCounted(_)
            | StartFailed::Head(_)
            | StartFailed::FileAuthority(_)
            | StartFailed::Clock => Part::Store,
            StartFailed::Driver(_) => Part::Driver,
            StartFailed::Commands(_) => Part::Commands,
            StartFailed::Point(_) | StartFailed::Watch(_) => Part::Collection,
            StartFailed::Rule(_) | StartFailed::NotRecorded(_) => Part::Scan,
            StartFailed::Listen(_) => Part::Api,
            StartFailed::Events(part, _)
            | StartFailed::Claims(part, _)
            | StartFailed::Thread(part, _)
            | StartFailed::NoAnswer(part) => *part,
            StartFailed::Ended(ended) => ended.part,
        })
    }
}

/// Whether each part did not stop in time and was given up. The names are the codes of the parts that are stopped before
/// the entry is written.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a kind that lowers authority has fixed fields and no list"
)]
struct GivenUp {
    api: bool,
    scan_thread: bool,
    event_recorder: bool,
    command_authority: bool,
    driver: bool,
    collection: bool,
    loader: bool,
    state_writer: bool,
}

impl GivenUp {
    fn of(steps: &[(Part, StepEnd)]) -> Self {
        let is = |part| steps.contains(&(part, StepEnd::TookTooLong));
        Self {
            api: is(Part::Api),
            scan_thread: is(Part::Scan),
            event_recorder: is(Part::Recorder),
            command_authority: is(Part::Commands),
            driver: is(Part::Driver),
            collection: is(Part::Collection),
            loader: is(Part::Loader),
            state_writer: is(Part::StateWriter),
        }
    }
}

/// A number, or that nobody knows it, which is never a 0.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
enum Count {
    /// Nobody knows it.
    NotKnown,
    /// So many.
    #[serde(untagged)]
    Known(usize),
}

impl Count {
    fn of(count: Option<usize>) -> Self {
        count.map_or(Self::NotKnown, Self::Known)
    }
}

/// Why a start was not counted. Nothing of it is stored then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotCounted {
    /// The counter was not raised.
    Number(NotRaised),
    /// The journal did not take the entry of the start.
    Entry(NotAppended),
    /// The number is none that a stamp takes.
    NoStart(NotAStart),
    /// What there is to say of the start makes no entry.
    NoEntry(NotAnEntry),
    /// The operating system gives no random numbers for the id of the node's own service or of the journal.
    NoId,
}

impl From<StoreError> for NotCounted {
    fn from(error: StoreError) -> Self {
        Self::Number(error.into())
    }
}

impl From<NotRaised> for NotCounted {
    fn from(error: NotRaised) -> Self {
        Self::Number(error)
    }
}

impl From<NotAppended> for NotCounted {
    fn from(error: NotAppended) -> Self {
        Self::Entry(error)
    }
}

impl From<NotAStart> for NotCounted {
    fn from(error: NotAStart) -> Self {
        Self::NoStart(error)
    }
}

impl From<NotAnEntry> for NotCounted {
    fn from(error: NotAnEntry) -> Self {
        Self::NoEntry(error)
    }
}

impl fmt::Display for NotCounted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(error) => error.fmt(f),
            Self::Entry(error) => error.fmt(f),
            Self::NoStart(error) => error.fmt(f),
            Self::NoEntry(error) => error.fmt(f),
            Self::NoId => f.write_str("the operating system gives no random numbers for an id"),
        }
    }
}

impl Error for NotCounted {}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::io::ErrorKind;

    use kelva_base::clock::trust::SimulatedTrust;
    use kelva_base::store::ChangeError;
    use kelva_base::supervision::ChildState;
    use kelva_drivers::bacnet::InvalidSettings;
    use kelva_drivers::contract::WatchRefused;
    use kelva_faults::store::StoreError as EventsError;
    use kelva_points::command::StartRefused;
    use kelva_points::table::InvalidPoint;
    use kelva_runtime::binding::{BindingCause, BindingError};
    use serde_json::json;

    use super::super::{NotJournaled, NotLocked, NotRecorded, supervisor};
    use super::*;
    use crate::head::NoHead;

    // The words of the fields that have a few only, for the schemas.
    pub(super) fn parts() -> impl Serialize {
        Part::ALL.map(Part::code)
    }

    pub(super) fn a_part_or_none() -> impl Serialize {
        let parts = Part::ALL.map(|part| Some(part.code()));
        parts.into_iter().chain([None]).collect::<Vec<_>>()
    }

    pub(super) fn states() -> impl Serialize {
        ChildState::ALL.map(ChildState::code)
    }

    pub(super) fn causes() -> impl Serialize {
        supervisor::Cause::ALL.map(supervisor::Cause::code)
    }

    fn stamps() -> Stamps {
        let boot = BootId::new("first").unwrap();
        let trust = SimulatedTrust::untrusted().trust();
        Stamps::new(Clock::system(), trust, boot, Some(i64::MAX.unsigned_abs())).unwrap()
    }

    fn id() -> ServiceId {
        ServiceId::mint(UNIX_EPOCH, [255; 10]).unwrap()
    }

    /// Whatever happens at a stop, there is room to say it.
    #[test]
    fn an_entry_of_a_stop_or_a_start_fits_with_every_field_at_its_longest() {
        for part in Part::ALL {
            for cause in [
                Cause::Asked,
                Cause::PartEnded(part),
                Cause::StartFailed(part),
            ] {
                let mut stopped = Stopped::of(cause, &[], None);
                stopped.not_stored_before = u64::MAX;
                for count in [None, Some(usize::MAX)] {
                    let count = Count::of(count);
                    (stopped.claims_left, stopped.ends_not_stored) = (count, count);
                    entry(stamps().now(), id(), stopped.clone()).unwrap();
                }
            }
        }
        let started = Started {
            node_version: env!("CARGO_PKG_VERSION"),
            engine_version: engine_version(),
            run_before: RunBefore::Stopped { entry: u64::MAX },
        };
        entry(stamps().now(), id(), started).unwrap();
    }

    /// The store and the entry itself come after it, so it says nothing of those.
    #[test]
    fn each_part_that_was_given_up_is_named_by_its_code() {
        let mut named = Vec::new();
        for part in Part::ALL {
            let steps = Part::ALL.map(|other| {
                let end = if other == part {
                    StepEnd::TookTooLong
                } else {
                    StepEnd::InOrder
                };
                (other, end)
            });
            let given_up = json!(Stopped::of(Cause::Asked, &steps, None))["given_up"].clone();
            let given_up = given_up.as_object().unwrap().iter();
            let given_up = given_up.filter(|(_, is_so)| **is_so == json!(true));
            let given_up: Vec<_> = given_up.map(|(name, _)| name.clone()).collect();
            assert!(
                given_up.is_empty() || given_up == [part.code()],
                "{part}: {given_up:?}"
            );
            named.extend(given_up);
        }
        let expected = [
            "driver",
            "command_authority",
            "collection",
            "event_recorder",
            "scan_thread",
            "loader",
            "state_writer",
            "api",
        ];
        assert_eq!(named, expected);
    }

    /// The entries of an earlier start than the one before are no word of it, whatever they are.
    #[test]
    fn how_the_run_before_ended_is_told_by_its_own_entries_only() {
        let place = |sequence, start| {
            Some(Place {
                sequence,
                start: Some(start),
            })
        };
        for (start, started, stopped, expected) in [
            (1, None, None, json!({"ended": "first_start"})),
            // The numbers began again, and what is there is of runs before that.
            (1, place(8, 4), place(9, 4), json!({"ended": "not_known"})),
            (1, place(1, 1), None, json!({"ended": "not_known"})),
            (1, None, place(2, 1), json!({"ended": "not_known"})),
            (
                2,
                place(3, 1),
                place(2, 1),
                json!({"ended": "without_notice"}),
            ),
            (
                5,
                place(8, 4),
                place(9, 4),
                json!({"ended": "stopped", "entry": 9}),
            ),
            (
                5,
                place(8, 4),
                place(7, 3),
                json!({"ended": "without_notice"}),
            ),
            (5, place(8, 4), None, json!({"ended": "without_notice"})),
            (5, place(6, 3), place(7, 3), json!({"ended": "not_known"})),
            (5, None, None, json!({"ended": "not_known"})),
        ] {
            let found = json!(RunBefore::of(start, started, stopped));
            assert_eq!(found, expected, "{start} {started:?} {stopped:?}");
        }
    }

    /// A stop during the start is asked for, and nothing has failed.
    #[test]
    fn the_cause_of_a_failed_start_is_the_part_that_failed() {
        let ended = super::super::Ended {
            part: Part::Driver,
            cause: "the words of a device".to_owned(),
        };
        let point = kelva_base::id::PointId::mint(UNIX_EPOCH, [1; 10]).unwrap();
        let events = |part| StartFailed::Events(part, EventsError::Full);
        let not_counted = ChangeError::NotStored(NotCounted::NoId);
        let not_bound = BindingError {
            input: "fan".to_owned(),
            cause: BindingCause::NotBound,
        };
        assert_eq!(Cause::from(&StartFailed::Asked), Cause::Asked);
        for (why, expected) in [
            (
                StartFailed::Lock(NotLocked::InUse("node.db".into())),
                Part::Store,
            ),
            (StartFailed::Store(StoreError::Gone), Part::Store),
            (StartFailed::NotCounted(not_counted), Part::Store),
            (
                StartFailed::FileAuthority(NotJournaled::Store(StoreError::Gone)),
                Part::Store,
            ),
            (StartFailed::Head(Box::new(NoHead::NotAlone)), Part::Store),
            (StartFailed::Clock, Part::Store),
            (events(Part::Recorder), Part::Recorder),
            (events(Part::Api), Part::Api),
            (
                StartFailed::Driver(InvalidSettings::DeviceInstance(u32::MAX)),
                Part::Driver,
            ),
            (
                StartFailed::Commands(StartRefused::AllowedTwice(point)),
                Part::Commands,
            ),
            (StartFailed::Claims(Part::Api, StoreError::Gone), Part::Api),
            (
                StartFailed::Point(InvalidPoint::DuplicateId(point)),
                Part::Collection,
            ),
            (StartFailed::Watch(WatchRefused::Stopped), Part::Collection),
            (StartFailed::Rule(not_bound), Part::Scan),
            (StartFailed::NotRecorded(NotRecorded::NoId), Part::Scan),
            (
                StartFailed::Thread(Part::Scan, ErrorKind::OutOfMemory.into()),
                Part::Scan,
            ),
            (StartFailed::Listen(ErrorKind::AddrInUse.into()), Part::Api),
            (StartFailed::NoAnswer(Part::Recorder), Part::Recorder),
            (StartFailed::Ended(ended), Part::Driver),
        ] {
            assert_eq!(Cause::from(&why), Cause::StartFailed(expected), "{why}");
        }
    }
}
