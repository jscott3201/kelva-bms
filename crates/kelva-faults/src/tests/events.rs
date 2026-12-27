//! Events that are made by hand, stored as the node stores them, and entries of other kinds between them.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use kelva_base::clock::SimulatedClock;
use kelva_base::journal::{self, Act, Body, Entry, EntryKind, NodeService, Stamp, Subject, Who};
use kelva_base::store::{Done, ServiceWriter};
use kelva_runtime::frame::{
    Answer, HeldInput, HoldCause, NotEvaluated, NotRunning, Parked, RunStart,
};
use rusqlite::Connection;
use serde::Serialize;

use super::fan::{Folder, equipment, held, recorder_id, rule, stamps, start};
use crate::event::{self, AnswerEvent, Evaluated, Lost, RunRecord, StoredEvent};
use crate::reader::EventReader;
use crate::store::{StoreError, insertion, open_to_record};

/// Each is due at a time of its own, later than all before it, as in the node. Else it would be there already.
pub(crate) fn event(answer: Answer) -> AnswerEvent {
    static MADE: AtomicU64 = AtomicU64::new(0);
    AnswerEvent {
        subject: event::Subject {
            rule: "AHU-0039".to_owned(),
            program: rule().identity().clone(),
            equipment: equipment(1),
        },
        session: 1,
        answer,
        run: RunRecord {
            number: 2,
            cause: RunStart::InputsBack,
            stored_state: None,
            offset: Duration::from_millis(2500),
            origin: Duration::from_secs(5),
        },
        frame: 7,
        engine_time: Duration::from_secs(35),
        due: Duration::from_secs(40 + MADE.fetch_add(1, Ordering::Relaxed)),
        read_at: start(),
        continuous: true,
        out_of_service_input: false,
        inputs: Vec::new(),
        outputs: Vec::new(),
        evaluated: Evaluated::default(),
        refused: 0,
        lost: Lost::default(),
    }
}

/// One of each answer that there is.
pub(crate) fn every_answer(causes: &[HoldCause]) -> Vec<Answer> {
    let not_running = |reason| Answer::NotEvaluated(NotEvaluated::NotRunning(reason));
    let parked = |why| not_running(NotRunning::Parked(why));
    let mut answers = vec![
        Answer::Fault,
        Answer::Clear,
        Answer::NotEvaluated(NotEvaluated::Restarted),
        Answer::NotEvaluated(NotEvaluated::EngineRefused("too big".to_owned())),
        not_running(NotRunning::Loading),
        parked(Parked::ClockOutOfRange("too late".to_owned())),
        parked(Parked::Panicked),
        parked(Parked::EngineNotBuilt("no such block".to_owned())),
        parked(Parked::EngineBuildStalled),
        parked(Parked::ProgramUnreadable),
    ];
    for &cause in causes {
        answers.push(held("x", cause));
        for overdue in [false, true] {
            let waiting_for = HeldInput {
                input: "x".into(),
                cause,
            };
            answers.push(not_running(NotRunning::Warming {
                waiting_for,
                overdue,
            }));
        }
    }
    answers
}

/// When everything here was found.
pub(crate) fn found() -> Stamp {
    stamps(SimulatedClock::starting_at(start()).clock()).now()
}

/// Tries to store the event as the node does, at the first try.
pub(crate) fn store(writer: &mut ServiceWriter, event: &AnswerEvent) -> Done {
    let insertion = insertion(event, &found(), recorder_id(), false).unwrap();
    writer.change(&insertion).unwrap()
}

/// Stores the events as the node does, and gives a connection to do what the node never does.
pub(crate) fn by_hand(folder: &Folder, events: &[AnswerEvent]) -> Connection {
    let mut writer = open_to_record(&folder.store()).unwrap();
    for event in events {
        assert!(matches!(store(&mut writer, event), Done::Stored(Some(1..))));
    }
    Connection::open(folder.file()).unwrap()
}

/// Everything after `sequence` in one page.
pub(crate) fn read_after(file: &Path, sequence: u64) -> Result<Vec<StoredEvent>, StoreError> {
    let reader = EventReader::open(file)?;
    Ok(reader.after(sequence, NonZeroUsize::MAX)?.events)
}

/// What another part of the node has to say.
#[derive(Serialize)]
struct Other {
    number: u64,
}

impl Body for Other {
    const KIND: EntryKind = EntryKind::listed("faults.other.said");
}

/// Appends as many entries of another kind.
pub(crate) fn others(folder: &Folder, count: u64) {
    append(
        folder,
        NodeService::Node,
        (0..count).map(|number| Other { number }),
    );
}

/// Appends entries about the equipment, by this part of the node.
pub(crate) fn append<B: Body>(
    folder: &Folder,
    service: NodeService,
    bodies: impl IntoIterator<Item = B>,
) {
    let mut writer = folder
        .store()
        .writer(&[journal::SHAPE, journal::SUBJECT_SHAPE]);
    let entry = |body| {
        Entry::of(Act {
            stamp: found(),
            source: None,
            operation: None,
            actor: Who::Service {
                service,
                id: recorder_id(),
            }
            .into(),
            subject: Subject::of(equipment(1)),
            others: Vec::new(),
            outcome: None,
            body,
        })
    };
    let entries = bodies.into_iter().map(|body| entry(body).unwrap());
    let entries: Vec<_> = entries.collect();
    let appended = writer.as_mut().unwrap().change(|change| {
        entries
            .iter()
            .try_for_each(|entry| journal::append(change, entry).map(drop))
    });
    appended.unwrap();
}
