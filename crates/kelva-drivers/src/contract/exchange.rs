//! Why a driver asked a device something, and what came of it.

use std::collections::VecDeque;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kelva_base::clock::Moment;
use kelva_base::id::{AgentId, ApplicationId, DeviceId, PersonId, PointId, ServiceId};

use super::sample::ProtocolError;

/// Why a request is made. Each cause has an account of its own in [`Usage`](super::Usage).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cause {
    /// To collect the values of points, and to find devices and points for that.
    Collection,
    /// To carry out a command, or to read what came of it.
    CommandAuthority,
    /// To look for a fault. Only this cause has a limit of its own, so that no one who looks for a
    /// fault holds up collection.
    Diagnose {
        /// Who looks.
        principal: Principal,
    },
}

/// Who is behind a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Principal {
    /// A person.
    Person(PersonId),
    /// An agent.
    Agent(AgentId),
    /// A service of the node.
    Service(ServiceId),
    /// An application outside the node.
    Application(ApplicationId),
}

/// The number of an [`Exchange`] in its network's log. Numbers rise by one from 1 for as long as the
/// driver runs, and say nothing across two starts of the node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExchangeId(u64);

impl ExchangeId {
    /// The number itself.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// One record of the exchange log: what was asked, for whom, and what came of it.
///
/// **Look at [`covers`](Self::covers) first.** A record stands for one request with its answer, or
/// for one call of the driver that may have made several. A record of a call must not be read as one
/// request: its duration is no round trip, and its outcome is that of all its requests together.
#[derive(Clone, Debug, PartialEq)]
pub struct Exchange {
    /// Its number in the log.
    pub id: ExchangeId,
    /// Whether this is one request, or one call that may have made several.
    pub covers: Covers,
    /// The device that was asked, or `None` for a question to a whole network.
    pub device: Option<DeviceId>,
    /// Why it was asked.
    pub cause: Cause,
    /// What was asked.
    pub operation: Operation,
    /// When it began, before any wait for the request limits.
    pub began: Moment,
    /// When it ended: the answer arrived, or nobody waited for one any more.
    pub ended: Moment,
    /// What came of it.
    pub outcome: Outcome,
    /// What went over the wire, as far as it is known.
    pub wire: Wire,
    /// The octets of the texts and of the data that does not decode in the answer, as the device
    /// sent them. The log keeps a limited number of octets and lets the oldest go first, so the list
    /// may be empty in a record that had some.
    pub texts: Vec<RawText>,
}

/// What one [`Exchange`] stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Covers {
    /// One request and its answer. No driver gives this yet.
    Request,
    /// One call of the driver, with every request it made.
    Call {
        /// How many requests were sent. 0 when the call failed before it sent any.
        requests: u32,
        /// How long they waited for the request limits, all together.
        waited: Duration,
    },
}

/// What a request was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operation {
    /// Looking for devices.
    Scan,
    /// Listing what a device offers.
    Inventory,
    /// A regular read of the points that are collected.
    Poll,
    /// A read of points at someone's wish.
    ReadNow,
    /// Asking a lost device whether it is back.
    Probe,
    /// Writing one value, with the reads of its slot before and after.
    Write,
    /// Releasing one slot, with the reads of it before and after.
    Release,
    /// Reading who holds a point.
    Inspect,
}

/// What came of a request, or of all the requests of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    /// The device answered, with everything asked.
    Answered,
    /// The device answered, and refused, garbled or left out part of what was asked.
    AnsweredInPart {
        /// How many of the things asked got no value.
        problems: u32,
    },
    /// The device turned the whole request down.
    Refused(ProtocolError),
    /// An answer came that cannot be read, or that does not say which device gave it.
    Unreadable,
    /// Another device answered than the one that was meant.
    WrongDevice,
    /// No answer came in time, or not all of it.
    NoAnswer,
    /// A router on the way refused it, or the node knows no way to the device.
    NoRoute,
    /// The node's own link failed.
    LinkFailed,
    /// The driver sent nothing of what was to change the device: what it read before spoke against it, or
    /// something that happened meanwhile.
    Withheld,
    /// Nobody waited for the end: the caller left or had no more time, or the driver failed.
    Abandoned,
}

/// What went over the wire for one request.
///
/// Every field is `None` when it is not known. That is so for every record that covers a whole call,
/// because a call has no one transaction, size or round trip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wire {
    /// The protocol's number for the service or function.
    pub service: Option<u32>,
    /// The protocol's transaction number, such as a BACnet invoke id.
    pub transaction: Option<u32>,
    /// The size of the request in octets.
    pub request_octets: Option<u32>,
    /// The size of the answer in octets.
    pub answer_octets: Option<u32>,
    /// From the moment the request was sent to the arrival of its answer.
    pub round_trip: Option<Duration>,
    /// The error that the device answered with.
    pub error: Option<ProtocolError>,
    /// The number of the request's frame in the capture that ran.
    pub frame: Option<u64>,
}

/// Octets from one point's answer, as the device sent them. They are not safe to show as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawText {
    /// The point whose answer it was.
    pub point: PointId,
    /// The value with its protocol tag, or the beginning of it.
    pub octets: Vec<u8>,
    /// Whether there was more.
    pub cut: bool,
}

/// Part of the exchange log, oldest record first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExchangePage {
    /// The records.
    pub records: Vec<Arc<Exchange>>,
    /// How many records after the one asked for were gone before they were read.
    pub missed: u64,
}

/// What a driver knows of an exchange when it ends. The log numbers it.
pub(crate) struct Ended {
    pub(crate) covers: Covers,
    pub(crate) device: Option<DeviceId>,
    pub(crate) cause: Cause,
    pub(crate) operation: Operation,
    pub(crate) began: Moment,
    pub(crate) ended: Moment,
    pub(crate) outcome: Outcome,
    pub(crate) texts: Vec<RawText>,
}

/// The last exchanges of one network, in memory. It holds no more records and no more octets of text
/// than its limits.
#[derive(Debug)]
pub(crate) struct ExchangeLog {
    ring: Mutex<Ring>,
    longest: NonZeroUsize,
    text_octets: usize,
}

#[derive(Debug, Default)]
struct Ring {
    records: VecDeque<Arc<Exchange>>,
    /// The number given last.
    last: u64,
    /// The octets of text in all records.
    text_octets: usize,
    /// How many texts there are in all records.
    texts: usize,
    /// The numbers of the records that hold any, the oldest first.
    with_texts: VecDeque<u64>,
}

impl ExchangeLog {
    pub(crate) fn new(longest: NonZeroUsize, text_octets: usize) -> Self {
        Self {
            ring: Mutex::default(),
            longest,
            text_octets,
        }
    }

    /// Records an exchange that ended, and lets go of what no longer fits.
    pub(crate) fn record(&self, ended: Ended) -> ExchangeId {
        let mut ring = self.ring();
        ring.last += 1;
        let id = ExchangeId(ring.last);
        if ring.records.len() >= self.longest.get()
            && let Some(oldest) = ring.records.pop_front()
        {
            ring.text_octets -= octets_in(&oldest);
            ring.texts -= oldest.texts.len();
            if ring.with_texts.front() == Some(&oldest.id.0) {
                ring.with_texts.pop_front();
            }
        }
        let record = Exchange {
            id,
            covers: ended.covers,
            device: ended.device,
            cause: ended.cause,
            operation: ended.operation,
            began: ended.began,
            ended: ended.ended,
            outcome: ended.outcome,
            wire: Wire::default(),
            texts: ended.texts,
        };
        if !record.texts.is_empty() {
            ring.text_octets += octets_in(&record);
            ring.texts += record.texts.len();
            ring.with_texts.push_back(id.0);
        }
        ring.records.push_back(Arc::new(record));
        ring.let_texts_go(self.text_octets);
        id
    }

    /// Up to `at_most` records that follow `after`, or the oldest ones when it is `None`.
    pub(crate) fn page(&self, after: Option<ExchangeId>, at_most: usize) -> ExchangePage {
        let ring = self.ring();
        let wanted = after.map_or(0, ExchangeId::get).saturating_add(1);
        let oldest = ring.records.front().map_or(wanted, |record| record.id.0);
        let from = usize::try_from(wanted.saturating_sub(oldest)).unwrap_or(usize::MAX);
        ExchangePage {
            records: ring
                .records
                .iter()
                .skip(from)
                .take(at_most)
                .cloned()
                .collect(),
            missed: oldest.saturating_sub(wanted),
        }
    }

    /// About how many bytes of memory it takes now. It looks at no record for that, however many there are.
    pub(crate) fn memory(&self) -> usize {
        // The two counts of an `Arc` stand before what it shares.
        const RECORD: usize = 2 * size_of::<usize>() + size_of::<Exchange>();
        let ring = self.ring();
        let places = size_of_val(&ring.last) * ring.with_texts.capacity()
            + size_of::<Arc<Exchange>>() * ring.records.capacity();
        let texts = size_of::<RawText>() * ring.texts + ring.text_octets;
        places + RECORD * ring.records.len() + texts
    }

    fn ring(&self) -> MutexGuard<'_, Ring> {
        // No code that can panic runs between two changes that belong together.
        self.ring.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Ring {
    /// Drops the texts of the oldest records until `most` octets remain. The records stay.
    fn let_texts_go(&mut self, most: usize) {
        let Some(oldest) = self.records.front().map(|record| record.id.0) else {
            return;
        };
        while self.text_octets > most
            && let Some(number) = self.with_texts.pop_front()
            && let Ok(place) = usize::try_from(number - oldest)
            && let Some(record) = self.records.get_mut(place)
        {
            self.text_octets -= octets_in(record);
            self.texts -= record.texts.len();
            // A reader that holds the record keeps its own copy.
            Arc::make_mut(record).texts = Vec::new();
        }
    }
}

fn octets_in(record: &Exchange) -> usize {
    record.texts.iter().map(|text| text.octets.len()).sum()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::time::UNIX_EPOCH;

    use kelva_base::clock::SimulatedClock;

    use super::*;

    fn log(longest: usize, text_octets: usize) -> ExchangeLog {
        ExchangeLog::new(NonZeroUsize::new(longest).unwrap(), text_octets)
    }

    fn ended(text: usize) -> Ended {
        let now = SimulatedClock::starting_at(UNIX_EPOCH).clock().now();
        let point = PointId::mint(UNIX_EPOCH, [1; 10]).unwrap();
        let texts = (text > 0).then(|| RawText {
            point,
            octets: vec![0; text],
            cut: false,
        });
        Ended {
            covers: Covers::Call {
                requests: 1,
                waited: Duration::ZERO,
            },
            device: None,
            cause: Cause::Collection,
            operation: Operation::Poll,
            began: now,
            ended: now,
            outcome: Outcome::Answered,
            texts: texts.into_iter().collect(),
        }
    }

    fn ids(page: &ExchangePage) -> Vec<u64> {
        page.records.iter().map(|record| record.id.get()).collect()
    }

    #[test]
    fn the_log_holds_its_limit_and_tells_a_reader_how_many_records_it_missed() {
        let log = log(3, 0);
        assert_eq!(log.page(None, 10), ExchangePage::default());
        let first = log.record(ended(0));
        assert_eq!(ids(&log.page(None, 10)), [1]);
        assert_eq!(ids(&log.page(Some(first), 10)), [0; 0]);
        for _ in 0..4 {
            log.record(ended(0));
        }
        let page = log.page(Some(first), 10);
        assert_eq!((ids(&page), page.missed), (vec![3, 4, 5], 1));
        let page = log.page(None, 2);
        assert_eq!((ids(&page), page.missed), (vec![3, 4], 2));
        let last = page.records.last().map(|record| record.id);
        let page = log.page(last, 2);
        assert_eq!((ids(&page), page.missed), (vec![5], 0));
    }

    #[test]
    fn an_id_from_the_future_gives_an_empty_page() {
        let log = log(3, 0);
        log.record(ended(0));
        let page = log.page(Some(ExchangeId(u64::MAX)), 10);
        assert_eq!(page, ExchangePage::default());
    }

    #[test]
    fn the_oldest_texts_go_first_and_their_records_stay() {
        let log = log(10, 10);
        for octets in [4, 0, 4, 4] {
            log.record(ended(octets));
        }
        let kept = |page: ExchangePage| -> Vec<usize> {
            page.records.iter().map(|one| octets_in(one)).collect()
        };
        assert_eq!(kept(log.page(None, 10)), [0, 0, 4, 4]);
        // One that is too large by itself is not kept either.
        log.record(ended(11));
        assert_eq!(kept(log.page(None, 10)), [0; 5]);
        log.record(ended(10));
        assert_eq!(kept(log.page(None, 10)), [0, 0, 0, 0, 0, 10]);
    }

    /// The ring makes room for records and texts in steps, and no row here needs another one.
    #[test]
    fn the_log_takes_what_its_records_and_their_texts_take_and_no_more_once_it_is_full() {
        let log = log(100, 1_000);
        assert_eq!(log.memory(), 0);
        for _ in 0..100 {
            log.record(ended(0));
        }
        let full = log.memory();
        let records = 100 * size_of::<Exchange>();
        assert!((records..records * 3 / 2).contains(&full), "{full}");
        log.record(ended(0));
        assert_eq!(log.memory(), full);
        let text = |octets| {
            log.record(ended(octets));
            log.memory() - full
        };
        let one = text(300);
        assert!((300 + size_of::<RawText>()..500).contains(&one), "{one}");
        // Its place is there already.
        assert_eq!(text(500), one + 500 + size_of::<RawText>());
        assert_eq!(text(900), one + 600, "the two before it are gone");
        for _ in 0..100 {
            log.record(ended(0));
        }
        let places = one - 300 - size_of::<RawText>();
        assert_eq!(log.memory(), full + places, "no text is left");
        let mut several = ended(10);
        several.texts = vec![several.texts[0].clone(); 3];
        log.record(several);
        let texts = 3 * (size_of::<RawText>() + 10);
        assert_eq!(log.memory(), full + places + texts);
    }

    #[test]
    fn a_record_that_leaves_the_ring_frees_the_room_of_its_texts() {
        let log = log(2, 8);
        for _ in 0..100 {
            log.record(ended(4));
        }
        let page = log.page(None, 10);
        assert!(page.records.iter().all(|one| octets_in(one) == 4));
    }
}
