//! What is kept when the answer of a rule changes.

use std::time::{Duration, SystemTime};

use kelva_base::id::EquipmentId;
use kelva_runtime::frame::{Answer, InputRecord, Output, RunStart};
use kelva_runtime::restart::Decided;
use kelva_runtime::rule::ProgramIdentity;

use crate::journal::code::Code;

/// An event as it is stored, with its place among all events.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredEvent {
    /// The place of the event among those of all rules. The first is 1, and each one after it is higher
    /// than all before it, also after a restart. The order of events is this number and never a time.
    pub sequence: u64,
    /// What happened.
    pub event: AnswerEvent,
}

/// One frame of a rule that said something else than the frame before it, or before which frames are lost.
///
/// There is one for each change of the answer, of its reason, of the cause in it and of the
/// [mark](Self::out_of_service_input) on it, for each new run of the program, and for the first frame after
/// the recorder started. There is also one for the first frame after a gap, with what is
/// [`lost`](Self::lost), when it says the same as the one before the gap: a fault can have come and gone
/// there. While such an event waits for the disk the next one takes its count over, so a disk that stalls
/// again and again leaves one of them each time that it recovers.
///
/// Every frame that was recorded between an event and the next one of the same rule, equipment and
/// [`session`](Self::session) said the same. That is not to say that it held until then: when the next event
/// says that something is lost before it, nobody knows what the rule said in that.
///
/// When the next event is of another session, nobody knows what the rule said between the two, or for how long
/// the node was down. A node that was killed took with it the frames in the queue and the events that waited
/// for the disk, and no count of them is left: [`lost`](Self::lost) is zero in the first event after that. When only the
/// recorder was replaced, the first event of its session has the count.
///
/// A run in which the engine took no frame is no event by itself. A rule that the engine refuses begins a
/// new run in every frame, and would fill the disk: [`refused`](Self::refused) counts those frames.
///
/// It holds what the program saw and gave, and no judgement on how bad that is.
#[derive(Clone, Debug, PartialEq)]
pub struct AnswerEvent {
    /// The rule and the equipment.
    pub subject: Subject,
    /// Which start of the recorder for this rule and equipment it was, with the node or in the place of one that had
    /// failed. The first is 1. An event of an earlier session than the one that runs says nothing about now.
    pub session: u64,
    /// What the rule said.
    pub answer: Answer,
    /// The run of the program that the frame belongs to.
    pub run: RunRecord,
    /// The place of the frame in its run. The first is 0.
    pub frame: u64,
    /// The time that the program was told, from the start of its run, or on from its stored state in a
    /// [restored](RunStart::Restored) one. A replay needs this one. In a frame that was held no program was told it.
    pub engine_time: Duration,
    /// When the frame was due, on the monotonic clock. It counts from the
    /// [origin](RunRecord::origin) of the first run that the session saw, so it can be compared within a
    /// session and not between two.
    pub due: Duration,
    /// The civil time right after the inputs were copied, in UTC and to the microsecond. It is a label for
    /// a person: the clock can be set, so it can be earlier than in the event before.
    pub read_at: SystemTime,
    /// Whether the program ran and nothing was lost since the frame before it in the same run.
    pub continuous: bool,
    /// Whether the program ran on a value that the device says is out of service, and that may have been
    /// set by hand. An answer with this mark is not one that was measured: show it with the mark.
    pub out_of_service_input: bool,
    /// Every input as the frame saw it. A text that was [cut](kelva_points::text::FieldText::is_cut) comes
    /// back from the file without that mark.
    pub inputs: Vec<InputRecord>,
    /// Every output that the program gave. Empty when it did not run.
    pub outputs: Vec<Output>,
    /// When the rule last gave an answer, with this frame counted.
    pub evaluated: Evaluated,
    /// How many frames the engine refused since the event before, with this one counted. The engine refuses
    /// no frame that the gate let through as it should, so one is a defect to look into. Those after the last
    /// event are only in the [`Status`](crate::recorder::Status::frames_refused).
    pub refused: u64,
    /// What is missing before this event.
    pub lost: Lost,
}

/// Which rule watches which piece of equipment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    /// The id of the rule's bundle, such as `AHU-0039`.
    pub rule: String,
    /// The program of the rule that ran.
    pub program: ProgramIdentity,
    /// The equipment whose points it reads.
    pub equipment: EquipmentId,
}

/// The run of a program that a frame belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunRecord {
    /// The first run of an instance is 1.
    pub number: u64,
    /// Why the run began. In every one but a [restored](RunStart::Restored) one the program is in a fresh state.
    pub cause: RunStart,
    /// What the start of the node made of the state that the stop before it had stored. Every event of the first run with a
    /// frame that the engine accepted has it, from that frame on. It is `None` before that, and in every later run.
    pub stored_state: Option<StoredState>,
    /// Where in its period the instance ran: its [offset](kelva_runtime::offset::Offset), in whole milliseconds.
    /// A replay runs the frames at the same one. No other time here has it in it.
    pub offset: Duration,
    /// When its first frame was due, on the same count as [`AnswerEvent::due`].
    pub origin: Duration,
}

/// What a start of the node [decided](kelva_runtime::restart) about the state that the stop before it had stored of a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredState {
    /// Whether the rule went on from it, or why it started fresh.
    pub code: StoredStateCode,
    /// The time from the last frame that its engine accepted before the stop to the next one that could go on from that, as
    /// [`Decision::gap`](kelva_runtime::restart::Decision::gap) has it. An instant that
    /// [comes too soon](kelva_runtime::restart#an-instant-that-comes-too-soon) is none of those, but a rule that starts fresh
    /// runs at it. So its first frame can be earlier than this says. It is there for
    /// [`Restored`](StoredStateCode::Restored) and for [`GapTooLong`](StoredStateCode::GapTooLong), and for no other.
    pub gap: Option<Duration>,
}

impl StoredState {
    /// `None` when no start decides this: a gap where none counts, or none where it does.
    pub(crate) fn new(code: StoredStateCode, gap: Option<Duration>) -> Option<Self> {
        let is_measured = matches!(
            code,
            StoredStateCode::Restored | StoredStateCode::GapTooLong
        );
        (is_measured == gap.is_some()).then_some(Self { code, gap })
    }

    /// The same for what the runtime says. It is `None` for a code that has no case here, and a test sees to it that there is
    /// none.
    pub(crate) fn of(decided: Decided) -> Option<Self> {
        Self::new(StoredStateCode::from_code(decided.code)?, decided.gap)
    }
}

/// Why a rule went on from its stored state, or started fresh. The first that applies is given, in the
/// [order](kelva_runtime::restart#the-order-of-the-checks) of the checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredStateCode {
    /// The rule went on from it.
    Restored,
    /// Every rule of its class starts fresh, such as one that counts events.
    ClassStartsFresh,
    /// There was none.
    NoSnapshot,
    /// It could not be read, also because the store was busy for too long, or it was not as it had been stored.
    Damaged,
    /// It was not from the start right before this one. That one crashed, failed, or could not store any.
    NotTheLastStop,
    /// Another version of the engine had stored it.
    OtherEngineVersion,
    /// It was of another program, or of a rule that was bound to something else or in another way.
    OtherInstance,
    /// The engine did not take it, or the instance failed before it had an accepted frame with it. The log says how.
    RefusedByEngine,
    /// Nobody could tell how long the gap was.
    GapUnknown,
    /// The gap was so long that a reading may have been missed in it.
    GapTooLong,
}

/// When a rule last gave an answer, which is fault or clear and never not evaluated.
///
/// Both times are labels from the civil clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evaluated {
    /// The last frame known to have had an answer. `None` when none is known.
    ///
    /// After a stop [in order](crate::recorder#a-stop-in-order) that has left its entry it is the last one that was recorded.
    /// Nobody knows of the frames that the queue dropped after it, and the entry has their number. Without an entry it comes
    /// from the last event, so it can be older than the truth: a rule that was clear for a month and then lost power shows
    /// the day on which it became clear.
    ///
    /// It is never newer, but for one case. When the civil clock was set back since that frame, the time here is what the
    /// clock said then, which can be later than any time that it has said since.
    pub last: Option<SystemTime>,
    /// The first frame after it known to have had none. `None` when none is known, which does not say
    /// that the rule gives answers now.
    ///
    /// What was between the two is not known when the node was down then.
    pub not_since: Option<SystemTime>,
}

/// What is known to be missing between an event and the one before it from the same start of the node.
///
/// In the first event of a session zero means that nobody knows, and not that nothing is missing: see
/// [`AnswerEvent`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lost {
    /// How many frames came due since the event before and reached no record, because the queue was full.
    /// A frame that was missed, and that only a lost record told of, counts too.
    ///
    /// When it is not zero, a fault may have come and gone in those frames, and this number is all that is
    /// left of it. Frames that were lost after the last one that was recorded are in no event:
    /// [`Stopped`](crate::recorder::Stopped::frames_lost) has them.
    pub frames: u64,
    /// How many events could not be stored and were given up, because the storage failed for too long or because they were longer
    /// than the journal takes. They were between the event before and this one.
    ///
    /// One of which nobody knows whether it was stored counts too. If it was, it is the event before, and
    /// what it tells of the frames that were refused and lost before it is told by this one once more.
    pub events: u64,
}
