//! Recorders that fail at any place and are replaced, over any frames.

use std::panic::{AssertUnwindSafe, catch_unwind};

use kelva_base::store::faults::At;
use proptest::prelude::*;

use super::log::Log;
use super::replaced::Site;
use super::*;

/// What becomes of a recorder that is given up.
#[derive(Clone, Copy, Debug)]
enum Fails {
    /// It falls silent, or it dies, between two looks.
    Idle,
    /// It is on its way to the store with a copy of the oldest event, and comes there later.
    OnItsWay,
    /// Its next change is stored, and it does not hear of it.
    NotTold,
    /// It dies when its next change is about to be stored.
    InTheCommit,
    /// It dies while it makes an event of a frame.
    WithAFrame,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    /// The scan thread runs a frame with this command and status, and this out of service flag.
    Frame(bool, bool, bool),
    /// The recorder looks at its queue, and no pause holds it back.
    Look,
    /// Another connection begins or ends to keep the file locked.
    Lock(bool),
    /// The recorder is given up, and the next one begins. Somebody asks what is lost in between, or nobody does. The store
    /// takes the generation of the next one at once, or at a later look.
    Replace(Fails, bool, bool),
    /// The one that was given up last with a copy in its hand comes to the store.
    ComesLate,
}

fn any_step() -> impl Strategy<Value = Step> {
    let fails = prop::sample::select(vec![
        Fails::Idle,
        Fails::OnItsWay,
        Fails::NotTold,
        Fails::InTheCommit,
        Fails::WithAFrame,
    ]);
    prop_oneof![
        4 => Just(Step::Frame(false, false, false)),
        6 => Just(Step::Frame(true, false, false)),
        2 => any::<(bool, bool, bool)>().prop_map(|(on, runs, flag)| Step::Frame(on, runs, flag)),
        4 => Just(Step::Look),
        1 => any::<bool>().prop_map(Step::Lock),
        3 => (fails, any::<(bool, bool)>())
            .prop_map(|(fails, (is_asked, at_once))| Step::Replace(fails, is_asked, at_once)),
        1 => Just(Step::ComesLate),
    ]
}

/// The site, and what its scan thread knows of each frame.
struct Case {
    site: Site,
    lock: Connection,
    is_locked: bool,
    works: (Worker, Sender<Told>),
    /// Those that were given up on their way to the store, with what they are about to do there.
    late: Vec<(Worker, Next)>,
    /// The frames that got into the queue, and how many of them a recorder has taken out.
    recorded: Vec<Frame>,
    taken: usize,
    /// When each frame was read that the queue had no room for, and each that a recorder had in hand when it died.
    dropped: Vec<SystemTime>,
    in_hand: Vec<SystemTime>,
}

fn read_at(frame: &Frame) -> SystemTime {
    frame.read_at.civil()
}

impl Case {
    fn new() -> Self {
        let site = Site::new(NonZeroUsize::new(2).unwrap());
        Self {
            lock: other(&site.folder),
            works: site.next(),
            site,
            is_locked: false,
            late: Vec::new(),
            recorded: Vec::new(),
            taken: 0,
            dropped: Vec::new(),
            in_hand: Vec::new(),
        }
    }

    fn deliver(&mut self, frame: Frame) {
        let status = self.site.queue.status();
        let before = status.dropped();
        self.site.queue.deliver(frame.clone());
        if status.dropped() == before {
            self.recorded.push(frame);
        } else {
            self.dropped.push(read_at(&frame));
        }
    }

    fn look(&mut self) -> bool {
        let (worker, _) = &mut self.works;
        worker.recorder.writer.pass_over_the_pause();
        let goes_on = worker.goes_on();
        self.taken = self.recorded.len();
        goes_on
    }

    fn lock(&mut self, lock_it: bool) {
        if lock_it != self.is_locked {
            let statement = if lock_it {
                "BEGIN IMMEDIATE"
            } else {
                "ROLLBACK"
            };
            self.lock.execute_batch(statement).unwrap();
            self.is_locked = lock_it;
        }
    }

    fn replace(&mut self, fails: Fails, is_asked: bool, at_once: bool) {
        let backlog = self.site.backlog.clone();
        let mut on_its_way = None;
        match fails {
            Fails::Idle => {}
            Fails::OnItsWay => {
                // It has emptied the queue before.
                while self.works.0.take_next() == Some(Look::Took) {}
                self.taken = self.recorded.len();
                on_its_way = self.works.0.recorder.turn.act(|held| held.next()).flatten();
            }
            Fails::NotTold => {
                self.site.once(At::TheAnswer, move || backlog.end_turn());
                self.look();
            }
            Fails::InTheCommit => {
                self.site.once(At::TheCommit, || panic!("a defect"));
                let _ = catch_unwind(AssertUnwindSafe(|| self.look()));
                self.taken = self.recorded.len();
            }
            Fails::WithAFrame => {
                // The first frame that there is needs no period.
                if self.taken > 0 && self.taken < self.recorded.len() {
                    self.site.held().changes.has_a_period(Duration::ZERO);
                    let worker = &mut self.works.0;
                    let died = catch_unwind(AssertUnwindSafe(|| worker.goes_on()));
                    assert!(died.is_err());
                    self.site.held().changes.has_a_period(PERIOD);
                    self.in_hand
                        .push(read_at(&self.recorded.remove(self.taken)));
                }
            }
        }
        for at in [At::TheAnswer, At::TheCommit] {
            self.site.store.put_in(at, || ());
        }
        self.site.backlog.end_turn();
        if is_asked {
            let lost = self.site.backlog.left();
            assert_eq!(self.site.backlog.left(), lost);
            self.taken = self.recorded.len();
        }
        // A recorder that opens while the file is locked waits for five seconds.
        self.lock(false);
        let generation = |value: i64| {
            let sets = "UPDATE base_writer SET generation = ?";
            self.lock.execute(sets, [value]).unwrap();
        };
        let find = "SELECT generation FROM base_writer";
        let now = self.lock.query_row(find, [], |row| row.get(0)).unwrap();
        if !at_once {
            // Nobody can raise the highest number there is.
            generation(i64::MAX);
        }
        let next = self.site.next();
        if !at_once {
            generation(now);
        }
        assert_eq!(next.0.recorder.cannot_store().is_none(), at_once);
        let (given_up, _) = mem::replace(&mut self.works, next);
        self.late.extend(on_its_way.map(|next| (given_up, next)));
    }

    /// Whatever becomes of its change, it has nothing more to do here.
    fn comes_late(&mut self) {
        let Some((mut worker, next)) = self.late.pop() else {
            return;
        };
        let _ = match next {
            Next::Session(subject) => worker.recorder.learn_the_session(&subject),
            Next::Event(change) => {
                let insertion = worker.recorder.insertion(&change).unwrap();
                worker.recorder.store(&change, &insertion)
            }
        };
        assert!(!worker.goes_on());
    }

    fn step(&mut self, step: Step) {
        match step {
            Step::Frame(command, runs, out_of_service) => {
                let flags = out_of_service.then_some(DeviceFlags {
                    out_of_service: true,
                    ..DeviceFlags::default()
                });
                self.site.fan.take(STATUS, runs, flags);
                let frame = self.site.fan.frame_with_status_as_is(command);
                self.deliver(frame);
            }
            Step::Look => {
                self.look();
            }
            Step::Lock(lock_it) => self.lock(lock_it),
            Step::Replace(fails, is_asked, at_once) => self.replace(fails, is_asked, at_once),
            Step::ComesLate => self.comes_late(),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Every event that was found is in the file once and in its order, or the next one counts it among those that are lost.
    #[test]
    fn whatever_becomes_of_the_recorders_each_frame_is_told_of_once_or_counted_as_lost(
        steps in prop::collection::vec(any_step(), 1..100),
    ) {
        let (log, _guard) = Log::new();
        let mut case = Case::new();
        for step in steps {
            case.step(step);
        }
        case.lock(false);
        while !case.late.is_empty() {
            case.comes_late();
        }
        case.look();
        // So that everything that is lost has an event after it.
        let last = each_an_event(&mut case.site.fan, 1).pop().unwrap();
        case.deliver(last);
        let Case { site, works: (mut worker, tells), recorded, dropped, in_hand, .. } = case;
        worker.recorder.writer.pass_over_the_pause();
        drop(tells);
        prop_assert_eq!(ends(worker), Stopped::default());
        prop_assert_eq!(site.backlog.monitor().status().events_lost, in_hand.len() as u64);

        let events: Vec<_> = stored(&site.folder).into_iter().map(|it| it.event).collect();
        // Each has its line, from whoever has taken it off the list.
        prop_assert_eq!(log.lines().len(), events.len());
        let is_in_order = events.is_sorted_by(|one, next| {
            let is_later = one.session < next.session || one.due < next.due;
            one.read_at < next.read_at && one.session <= next.session && is_later
        });
        prop_assert!(is_in_order, "{:?}", events);
        // Every event says exactly what is missing between the one before and itself.
        let mut from = None;
        for event in &events {
            let between = |times: &[SystemTime]| {
                let missing = times.iter().filter(|&&at| Some(at) > from && at < event.read_at);
                missing.count() as u64
            };
            let lost = Lost {
                frames: between(&dropped) + between(&in_hand),
                events: between(&in_hand),
            };
            prop_assert_eq!(event.lost, lost);
            from = Some(event.read_at);
        }
        // Every frame that was recorded says what the last event up to it says.
        for frame in &recorded {
            let event = events.iter().rfind(|event| event.read_at <= read_at(frame)).unwrap();
            prop_assert_eq!(&event.answer, &frame.answer);
            prop_assert_eq!(event.run.number, frame.run.number);
            prop_assert_eq!(event.out_of_service_input, frame.out_of_service_input);
        }
    }
}
