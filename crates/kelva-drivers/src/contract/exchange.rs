//! Why a driver asked a device something, and what came of it.

use std::collections::VecDeque;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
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

/// The number of one call of the driver. Numbers rise by one from 1 in the order in which the calls begin, for as
/// long as the driver runs. They have nothing to do with the numbers of the records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallId(u64);

impl CallId {
    pub(crate) const fn new(number: u64) -> Self {
        Self(number)
    }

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
/// request: its duration is no round trip, and its outcome is what the driver makes of all its requests
/// together. The outcome of a request is what the protocol stack says, and never the driver's judgement.
///
/// The records of a call's requests stand before the record of the call. Otherwise the log has the order in
/// which the records came, which is not quite that of time: whoever needs that sorts by [`ended`](Self::ended).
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
    /// What it was for. A request has the operation of its call. One that no call made has none, and its
    /// [`Origin`] says what it was for.
    pub operation: Option<Operation>,
    /// When it began, before any wait for the request limits.
    ///
    /// The waits of several requests that one call has under way at once could not be told apart: the first that
    /// ends would begin too early, though never before its call, and the others too late. No call does that today.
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
    /// One request and its answer, also when the answer came in several parts.
    Request {
        /// Who made it.
        by: Asker,
    },
    /// One call of the driver, with every request it made.
    Call {
        /// The number of the call, which the records of its requests have too.
        call: CallId,
        /// How many requests were sent. 0 when the call failed before it sent any. The log can hold another
        /// number of records for them: the oldest go first, one that found no room was
        /// [dropped](super::NetworkHealth::unrecorded). The question for the number of the node's own network
        /// and a question to a whole network that the link refused have a record and do not count here. One that
        /// was given up while the link still sent it counts and has none.
        requests: u32,
        /// How long they waited for the request limits, all together.
        waited: Duration,
    },
}

/// Who made one request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Asker {
    /// This call of the driver.
    Call(CallId),
    /// The protocol stack, in its own time and for no call. Its [cause](Exchange::cause) is always
    /// [`Cause::Collection`].
    Stack(Origin),
}

/// What the protocol stack made a request of its own for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// To begin to collect points that it was told to watch: their first read, or a subscription.
    Asked,
    /// To renew a subscription.
    Renewal,
    /// To read points that the device sends nothing of by itself.
    Poll,
    /// To hold what the device sent by itself against a read.
    Check,
    /// For something that this version of the node does not know.
    Other,
}

/// What a call was for.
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
///
/// [`Sent`](Self::Sent), [`NotSent`](Self::NotSent) and [`Other`](Self::Other) are said of a request only.
/// [`AnsweredInPart`](Self::AnsweredInPart), [`WrongDevice`](Self::WrongDevice) and [`Withheld`](Self::Withheld)
/// are what the driver makes of a call, and no request has them. So a request can be answered, and its call
/// unreadable, because only the driver looks at what the answer holds.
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
    /// Of a call: an answer came that cannot be read, or that does not say which device gave it. Of a request:
    /// the answer had the wrong form, or its parts could not be put together and the node broke it off.
    Unreadable,
    /// Another device answered than the one that was meant.
    WrongDevice,
    /// No answer came in time that the node could read, or not all of it.
    NoAnswer,
    /// A router refused it, or there is no route.
    NoRoute,
    /// The node's own link failed or was closed. The request may have gone out.
    LinkFailed,
    /// It went out, and no answer is waited for.
    Sent,
    /// It never left the node. Of a write that is certain. A read that the link refused is called so too, and
    /// nobody knows whether the link had sent it all the same.
    NotSent,
    /// The driver sent nothing of what was to change the device: what it read before spoke against it, or
    /// something that happened meanwhile.
    Withheld,
    /// Nobody waited for the end: the caller left or had no more time, or the driver failed. The request may
    /// have gone out.
    Abandoned,
    /// It ended in a way that has no word here. The request may have gone out.
    Other,
}

/// What went over the wire for one request.
///
/// Every field is `None` when it is not known. That is so for every record that covers a whole call,
/// because a call has no one transaction, size or round trip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wire {
    /// The service or function that was asked for.
    pub service: Option<Service>,
    /// The protocol's transaction number, such as a BACnet invoke id.
    pub transaction: Option<u32>,
    /// The size of the request in octets. BACnet counts the data of the service only, without any header.
    pub request_octets: Option<u32>,
    /// The size of the answer in octets, counted in the same way. `None` when there was none, and
    /// when the device refused: that is an answer too, and its size is not known.
    pub answer_octets: Option<u32>,
    /// From the moment the request was ready to go to its end: the arrival of its answer, or when nobody waited any more.
    pub round_trip: Option<Duration>,
    /// The error that the device answered with.
    pub error: Option<ProtocolError>,
    /// The number of the request's frame in the capture that ran.
    pub frame: Option<u64>,
}

/// A service by the number that its protocol gives it. The kinds share numbers, so one says nothing without its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Service {
    /// A request that wants an answer.
    Confirmed(u32),
    /// A request that wants none.
    Unconfirmed(u32),
    /// A message of the network layer, which is no service of a device.
    Network(u32),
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
    pub(crate) operation: Option<Operation>,
    pub(crate) began: Moment,
    pub(crate) ended: Moment,
    pub(crate) outcome: Outcome,
    pub(crate) wire: Wire,
    pub(crate) texts: Vec<RawText>,
}

/// The last exchanges of one network, in memory. It holds no more records and no more octets of text
/// than its limits.
///
/// A request must not wait for the log, so its record goes into a [queue](Self::queue) before it. Whoever looks
/// into the log, or [records](Self::record) the end of a call, writes down first what waits there. Both happen under
/// the one lock of the log. So nobody has the last requests of a call in his hand while the call writes its own record.
pub(crate) struct ExchangeLog {
    ring: Mutex<Ring>,
    longest: NonZeroUsize,
    text_octets: usize,
    queue: SyncSender<Ended>,
    /// How many records the queue can hold.
    places: NonZeroUsize,
    /// How many found no place there.
    dropped: AtomicU64,
}

struct Ring {
    /// The other end of the queue.
    waiting: Receiver<Ended>,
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
    /// A log for the `longest` last records, with a queue before it that has so many `places`.
    pub(crate) fn new(longest: NonZeroUsize, text_octets: usize, places: NonZeroUsize) -> Self {
        let (queue, waiting) = sync_channel(places.get());
        Self {
            ring: Mutex::new(Ring {
                waiting,
                records: VecDeque::new(),
                last: 0,
                text_octets: 0,
                texts: 0,
                with_texts: VecDeque::new(),
            }),
            longest,
            text_octets,
            queue,
            places,
            dropped: AtomicU64::new(0),
        }
    }

    /// Puts the record of a request into the queue, or drops it and counts it when there is no place. This takes
    /// no lock and never waits for a place.
    pub(crate) fn queue(&self, ended: Ended) {
        if self.queue.try_send(ended).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// How many records found no place in the queue.
    pub(crate) fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Writes down what waits in the queue.
    pub(crate) fn take_in(&self) {
        drop(self.up_to_date());
    }

    /// The log with everything in it that had ended when this was called.
    fn up_to_date(&self) -> MutexGuard<'_, Ring> {
        let mut ring = self.ring();
        // No more than that were there, however fast others come.
        for _ in 0..self.places.get() {
            let Ok(ended) = ring.waiting.try_recv() else {
                break;
            };
            self.write(&mut ring, ended);
        }
        ring
    }

    /// Records a call that ended, after every request that ended before it.
    pub(crate) fn record(&self, ended: Ended) -> ExchangeId {
        self.write(&mut self.up_to_date(), ended)
    }

    /// Writes one record down, and lets go of what no longer fits.
    fn write(&self, ring: &mut Ring, ended: Ended) -> ExchangeId {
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
            wire: ended.wire,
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
        let ring = self.up_to_date();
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
        // The queue has its room from the start, and a mark beside each place.
        let queue = size_of::<(usize, Ended)>() * self.places.get();
        queue + places + RECORD * ring.records.len() + texts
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
        log_behind(4, longest, text_octets)
    }

    /// A log with a queue of so many places before it.
    fn log_behind(places: usize, longest: usize, text_octets: usize) -> ExchangeLog {
        let [places, longest] = [places, longest].map(|one| NonZeroUsize::new(one).unwrap());
        ExchangeLog::new(longest, text_octets, places)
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
                call: CallId(1),
                requests: 1,
                waited: Duration::ZERO,
            },
            device: None,
            cause: Cause::Collection,
            operation: Some(Operation::Poll),
            began: now,
            ended: now,
            outcome: Outcome::Answered,
            wire: Wire::default(),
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
        let queue = log.memory();
        assert!((4 * size_of::<Ended>()..5 * size_of::<Ended>()).contains(&queue));
        for _ in 0..100 {
            log.record(ended(0));
        }
        let full = log.memory();
        let full_ring = full - queue;
        let records = 100 * size_of::<Exchange>();
        assert!(
            (records..records * 3 / 2).contains(&full_ring),
            "{full_ring}"
        );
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

    fn request(answer_octets: u32) -> Ended {
        Ended {
            covers: Covers::Request {
                by: Asker::Call(CallId(1)),
            },
            wire: Wire {
                answer_octets: Some(answer_octets),
                ..Wire::default()
            },
            ..ended(0)
        }
    }

    /// What is known of the wire in each record, which only a request has here.
    fn octets(page: &ExchangePage) -> Vec<Option<u32>> {
        let records = page.records.iter();
        records.map(|record| record.wire.answer_octets).collect()
    }

    #[test]
    fn what_waits_in_the_queue_stands_before_the_call_that_ends_and_in_every_page() {
        let log = log(10, 0);
        log.queue(request(1));
        log.queue(request(2));
        assert_eq!(log.record(ended(0)), ExchangeId(3));
        log.queue(request(3));
        let page = log.page(None, 10);
        assert_eq!(octets(&page), [Some(1), Some(2), None, Some(3)]);
        assert_eq!((ids(&page), log.dropped()), (vec![1, 2, 3, 4], 0));
    }

    #[test]
    fn a_full_queue_drops_what_comes_and_counts_it_and_takes_more_once_it_is_empty() {
        let log = log_behind(2, 10, 0);
        for number in 1..=5 {
            log.queue(request(number));
        }
        assert_eq!(log.dropped(), 3);
        // A call never goes through the queue.
        log.record(ended(0));
        assert_eq!(octets(&log.page(None, 10)), [Some(1), Some(2), None]);
        log.queue(request(6));
        log.take_in();
        assert_eq!(log.dropped(), 3);
        let page = log.page(None, 10);
        assert_eq!(octets(&page), [Some(1), Some(2), None, Some(6)]);
    }

    /// Somebody else empties the queue again and again meanwhile, as the task of the network does.
    #[test]
    fn the_requests_of_a_call_stand_before_it_whoever_empties_the_queue_at_that_moment() {
        const CALLS: u32 = 20_000;
        let log = log_behind(8, 3 * CALLS as usize, 0);
        let is_over = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                while !is_over.load(Ordering::Relaxed) {
                    log.take_in();
                }
            });
            for call in 0..CALLS {
                log.queue(request(2 * call));
                log.queue(request(2 * call + 1));
                log.record(ended(0));
            }
            is_over.store(true, Ordering::Relaxed);
        });
        assert_eq!(log.dropped(), 0);
        let found = octets(&log.page(None, usize::MAX));
        let expected = |call| [Some(2 * call), Some(2 * call + 1), None];
        assert_eq!(found, (0..CALLS).flat_map(expected).collect::<Vec<_>>());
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
