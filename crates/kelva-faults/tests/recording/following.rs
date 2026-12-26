//! Readers that follow the events.

use std::fs;
use std::num::NonZeroUsize;
use std::thread;
use std::time::Instant;

use kelva_faults::reader::{EventReader, PageEnd};
use kelva_faults::store::StoreError;
use kelva_runtime::frame::{Answer, Frame, HoldCause};
use kelva_runtime::sink::FrameSink;

use crate::fan::{Fan, Folder, PERIOD, STATUS, equipment, warming};
use crate::support::{PATIENCE, record, record_for, start, stored};

/// Frames with one missed before each of them, so that each is an event.
fn each_an_event(fan: &mut Fan, count: usize) -> Vec<Frame> {
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        fan.clock.advance(PERIOD);
        frames.push(fan.frame(true, true));
    }
    frames
}

fn at_most(limit: usize) -> NonZeroUsize {
    NonZeroUsize::new(limit).unwrap()
}

#[test]
fn a_reader_that_stops_and_resumes_while_events_are_written_gets_each_of_them_once() {
    let folder = Folder::new();
    let file = folder.file();
    let mut fan = Fan::new();
    let frames = each_an_event(&mut fan, 600);
    let (mut queue, recording) = start(&file, equipment(1), fan.clock());

    let follower = thread::spawn({
        let file = file.clone();
        move || {
            let mut seen = Vec::new();
            let mut last = 0;
            let began = Instant::now();
            while seen.len() < 600 {
                assert!(began.elapsed() < PATIENCE, "only {} came", seen.len());
                // It comes back as a new one each time, with nothing but the number.
                let reader = EventReader::open(&file).unwrap();
                for limit in [1, 7, 50] {
                    let page = reader.after(last, at_most(limit)).unwrap();
                    assert!(page.events.len() <= limit);
                    last = page.events.last().map_or(last, |stored| stored.sequence);
                    assert!(page.newest >= last);
                    seen.extend(page.events);
                }
            }
            seen
        }
    });
    for frame in &frames {
        queue.deliver(frame.clone());
    }
    let seen = follower.join().unwrap();
    drop(queue);
    assert_eq!(recording.stop().unwrap().unstored, 0);

    let numbers: Vec<u64> = seen.iter().map(|stored| stored.sequence).collect();
    assert_eq!(numbers, (1..=600).collect::<Vec<u64>>());
    assert_eq!(seen, stored(&file));
    for (stored, frame) in seen.iter().zip(&frames) {
        assert_eq!(stored.event.run.number, frame.run.number);
    }
}

#[test]
fn a_page_ends_at_its_limit_or_at_a_megabyte_and_says_that_there_is_more() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let count = EventReader::LONGEST_PAGE + 1;
    record(&folder.file(), &each_an_event(&mut fan, count), fan.clock());

    let reader = EventReader::open(&folder.file()).unwrap();
    let newest = u64::try_from(count).unwrap();
    for limit in [1, 100] {
        let page = reader.after(0, at_most(limit)).unwrap();
        assert_eq!((page.events.len(), page.newest), (limit, newest));
        assert_eq!(page.end, PageEnd::Limit);
    }
    // Each of these events has more than a kilobyte.
    let first = reader.after(0, NonZeroUsize::MAX).unwrap();
    assert!((500..count).contains(&first.events.len()));
    assert_eq!((first.newest, first.end), (newest, PageEnd::Limit));
    let last = first.events.last().unwrap().sequence;
    let rest = reader.after(last, NonZeroUsize::MAX).unwrap();
    assert_eq!(rest.events[0].sequence, last + 1);
    assert_eq!(rest.events.last().unwrap().sequence, newest);
    assert_eq!(rest.end, PageEnd::Newest);
    let none = reader.after(newest, at_most(5)).unwrap();
    assert!(none.events.is_empty() && none.end == PageEnd::Newest);
}

#[test]
fn a_reader_with_a_number_from_another_file_can_tell() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    record(&folder.file(), &fan.until_clear(), fan.clock());
    let reader = EventReader::open(&folder.file()).unwrap();
    for sequence in [4, 1000, u64::MAX] {
        let page = reader.after(sequence, at_most(10)).unwrap();
        assert_eq!((page.events.len(), page.newest), (0, 3));
        assert!(page.newest < sequence);
    }
}

#[test]
fn the_latest_is_one_for_each_rule_and_equipment() {
    let folder = Folder::new();
    let file = folder.file();
    // The second one's events are stored between those of the first. Each stop has an entry too, which is no event.
    let mut fan = Fan::new();
    let frames = fan.trip_and_clear();
    record_for(equipment(2), &file, &frames[..9], fan.clock());
    record_for(equipment(1), &file, &frames[..1], fan.clock());
    record_for(equipment(3), &file, &frames, fan.clock());
    record_for(equipment(1), &file, &frames[..6], fan.clock());

    let reader = EventReader::open(&file).unwrap();
    let latest = reader.latest().unwrap();
    let found: Vec<_> = latest
        .iter()
        .map(|stored| {
            let event = &stored.event;
            (
                event.subject.equipment,
                event.session,
                event.answer.clone(),
                stored.sequence,
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (equipment(1), 2, Answer::Clear, 16),
            (equipment(2), 1, Answer::Fault, 4),
            (equipment(3), 1, Answer::Clear, 12),
        ]
    );
}

#[test]
fn a_reader_makes_no_file_and_no_table() {
    let folder = Folder::new();
    let refused = EventReader::open(&folder.file()).unwrap_err();
    assert_eq!(refused, StoreError::Gone);
    assert!(!folder.file().exists());

    fs::write(folder.file(), "").unwrap();
    let refused = EventReader::open(&folder.file()).unwrap_err();
    assert_eq!(refused, StoreError::NoTable);
    assert_eq!(fs::read(folder.file()).unwrap(), b"");

    // One byte more than the header of a log, so somebody has emptied the file. The log of the node says it.
    fs::write(folder.file().with_extension("db-wal"), [7; 33]).unwrap();
    let refused = EventReader::open(&folder.file()).unwrap_err().to_string();
    assert!(refused.contains("the file was emptied"), "{refused}");
}

#[test]
fn a_file_without_events_gives_none() {
    let folder = Folder::new();
    drop(start(&folder.file(), equipment(1), Fan::new().clock()));
    let reader = EventReader::open(&folder.file()).unwrap();
    let page = reader.after(0, at_most(10)).unwrap();
    assert_eq!((page.events, page.newest), (vec![], 0));
    assert_eq!(reader.latest().unwrap(), []);
}

#[test]
fn a_reader_that_was_open_before_sees_what_comes_after() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    drop(start(&folder.file(), equipment(1), fan.clock()));
    let reader = EventReader::open(&folder.file()).unwrap();
    assert_eq!(reader.latest().unwrap(), []);
    record(&folder.file(), &[fan.frame_as_is()], fan.clock());
    let latest = reader.latest().unwrap();
    let expected = warming(STATUS, HoldCause::NeverRead);
    assert_eq!(latest[0].event.answer, expected);
}
