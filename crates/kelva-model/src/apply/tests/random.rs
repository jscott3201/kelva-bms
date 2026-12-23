//! Random publishes, refusals, silences and restarts, against a small model.

use std::cell::Cell;

use proptest::prelude::*;
use proptest::test_runner::TestRunner;

use super::*;

/// The last one decides who may do what.
const NAMES: [&str; 3] = ["points", "drivers", "access"];

#[derive(Clone, Copy, Debug)]
enum Act {
    /// The next revision, and what each subsystem does with it from then on. Nothing for one that takes it.
    Publish([Option<Does>; 3]),
    /// One that hangs says yes or no.
    Says(usize, bool),
    /// Somebody puts right what is in the way of a subsystem.
    PutsRight(usize),
    AsksAgain,
    Later(u64),
    Restart,
}

/// What is to be known of a subsystem, worked out one act at a time and with no thread.
#[derive(Clone, Default)]
struct Model {
    may_go_back: bool,
    does: BTreeMap<u64, Does>,
    runs: Option<u64>,
    goes_back_to: Option<u64>,
    gap: Option<(u64, &'static str)>,
    /// What it says nothing of, and since when it should have.
    hangs: Option<(u64, u64)>,
    /// The head, and since when it should have said something of it, while it hangs on another revision.
    owes_head: Option<(u64, u64)>,
}

impl Model {
    fn is_given(&mut self, revision: u64, since: u64) {
        match self.does.get(&revision) {
            None => self.takes(revision),
            Some(Does::Refuses) => self.refuses(revision, "refused", since),
            Some(Does::Panics) => self.refuses(revision, "failed", since),
            Some(Does::Hangs) => self.hangs = Some((revision, since)),
        }
    }

    fn takes(&mut self, revision: u64) {
        (self.runs, self.goes_back_to) = (Some(revision), None);
        self.gap.take_if(|gap| gap.0 <= revision);
    }

    fn does_not_take(&mut self, revision: u64, why: &'static str) {
        if self.gap.is_none_or(|gap| gap.0 <= revision) {
            self.gap = Some((revision, why));
        }
    }

    fn refuses(&mut self, revision: u64, why: &'static str, now: u64) {
        self.does_not_take(revision, why);
        let before = self.goes_back_to.filter(|before| *before < revision);
        if let Some(before) = before.filter(|_| self.runs.is_none()) {
            self.is_given(before, now);
        }
    }

    fn is_to_take(&mut self, head: u64, since: u64) {
        match self.hangs {
            _ if self.runs == Some(head) => {}
            Some((on, _)) if on == head => {}
            Some(_) => {
                let gap = self.gap.map(|gap| gap.0);
                let first = self.owes_head.filter(|(before, _)| gap < Some(*before));
                self.owes_head = Some((head, first.map_or(since, |(_, since)| since)));
            }
            None => self.is_given(head, since),
        }
    }

    fn says(&mut self, is_yes: bool, now: u64) {
        let Some((revision, _)) = self.hangs.take() else {
            return;
        };
        let owes = self.owes_head.take();
        match (is_yes, owes) {
            (true, _) => self.takes(revision),
            // It is given the head, and nothing older before that.
            (false, Some(_)) => self.does_not_take(revision, "refused"),
            (false, None) => self.refuses(revision, "refused", now),
        }
        if let Some((head, since)) = owes {
            self.is_given(head, since);
        }
    }

    fn is_due(&mut self, now: u64) {
        let gap = self.gap.map(|gap| gap.0);
        let is_over = |it: &(u64, u64)| now >= it.1 + 60;
        // That it says nothing of the one that it has is news, also when it has refused the same one before.
        let on = self.hangs.filter(|on| is_over(on) && gap <= Some(on.0));
        let head = self.owes_head.filter(|it| is_over(it) && gap < Some(it.0));
        if let Some((revision, _)) = head.or(on) {
            self.gap = Some((revision, "no_answer"));
        }
    }

    fn starts(&mut self, head: u64, now: u64) {
        *self = Self {
            may_go_back: self.may_go_back,
            does: std::mem::take(&mut self.does),
            goes_back_to: self.runs.or(self.goes_back_to).filter(|_| self.may_go_back),
            ..Self::default()
        };
        self.is_given(head, now);
    }
}

/// A start in which everybody who hangs lets the time go on that they have.
fn starts(site: &Site, models: &[Model]) -> Node {
    let is_start = Arc::new(AtomicBool::new(true));
    let hands = NAMES.iter().zip(models).map(|(name, model)| {
        let (clock, is_start) = (site.clock.clone(), Arc::clone(&is_start));
        let does = model.does.clone();
        let hangs = model.does.clone();
        let hand = with(
            site,
            name,
            |it| it.may_go_back = model.may_go_back,
            move |given| {
                if is_start.load(Ordering::SeqCst) && hangs.get(&given) == Some(&Does::Hangs) {
                    clock.advance(LONGEST_SILENCE);
                }
            },
        );
        *lock(&hand.part.does) = does;
        hand
    });
    let node = node(site, hands.collect());
    is_start.store(false, Ordering::SeqCst);
    node
}

fn acts() -> impl Strategy<Value = Vec<Act>> {
    let does = prop_oneof![
        3 => Just(None),
        2 => Just(Some(Does::Refuses)),
        1 => Just(Some(Does::Panics)),
        2 => Just(Some(Does::Hangs)),
    ];
    let act = prop_oneof![
        4 => prop::array::uniform3(does).prop_map(Act::Publish),
        3 => (0..3_usize, any::<bool>()).prop_map(|(at, is_yes)| Act::Says(at, is_yes)),
        1 => (0..3_usize).prop_map(Act::PutsRight),
        1 => Just(Act::AsksAgain),
        2 => prop::sample::select(vec![1, 30, 59, 60]).prop_map(Act::Later),
        2 => Just(Act::Restart),
    ];
    prop::collection::vec(act, 1..14)
}

/// After each act the applier, the store and the subsystems themselves say the same of what each one runs, and so does the
/// model. Whether the store was ahead at any moment in between, each subsystem has looked itself.
#[test]
fn the_row_of_each_subsystem_says_what_it_really_runs_whatever_happens() {
    let config = ProptestConfig {
        cases: 100,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let seen = Cell::new([0_u32; 4]);
    let run = TestRunner::new(config).run(&acts(), |acts| {
        let mut site = site_with(1);
        let started = now(&site);
        let mut models = [true, true, false].map(|may_go_back| Model {
            may_go_back,
            ..Model::default()
        });
        let mut head = 1;
        models.iter_mut().for_each(|it| it.starts(head, 0));
        let mut node = starts(&site, &models);
        for act in acts {
            let now = |site: &Site| {
                let since = now(site).checked_duration_since(started);
                since.unwrap().as_secs()
            };
            match act {
                Act::Publish(does) => {
                    head += 1;
                    for ((model, hand), does) in models.iter_mut().zip(&node.hands).zip(does) {
                        if let Some(does) = does {
                            model.does.insert(head, does);
                            hand.does(head, does);
                        }
                    }
                    // One that hangs would refuse it.
                    if models.iter().any(|it| it.hangs.is_some()) {
                        prop_assert_eq!(node.publishes_past_them(&mut site), head);
                    } else {
                        prop_assert!(node.publishes(&mut site).is_ok());
                    }
                    let now = now(&site);
                    models.iter_mut().for_each(|it| it.is_to_take(head, now));
                }
                Act::Says(at, is_yes) => {
                    if models[at].hangs.is_some() {
                        node.hands[at].says(if is_yes { Ok(()) } else { Err("no room") });
                        models[at].says(is_yes, now(&site));
                    }
                }
                Act::PutsRight(at) => {
                    let does = std::mem::take(&mut models[at].does);
                    does.keys().for_each(|it| node.hands[at].takes(*it));
                }
                Act::AsksAgain => {
                    node.applier.offer_again();
                    let now = now(&site);
                    models.iter_mut().for_each(|it| it.is_to_take(head, now));
                }
                Act::Later(seconds) => site.clock.advance(Duration::from_secs(seconds)),
                Act::Restart => {
                    drop(node);
                    let now = now(&site);
                    models.iter_mut().for_each(|it| it.starts(head, now));
                    node = starts(&site, &models);
                }
            }
            node.settles(&site);
            let now = now(&site);
            for (at, model) in models.iter_mut().enumerate() {
                model.is_due(now);
                prop_assert_eq!(node.part(at).runs(), model.runs, "{} after {:?}", at, act);
                prop_assert_eq!(node.gap(at), model.gap, "{} after {:?}", at, act);
                let row = row(&site.folder.file(), NAMES[at]).unwrap();
                let (stored, known) = (row.goes_back_to, model.goes_back_to);
                prop_assert_eq!(stored, known, "{} after {:?}", at, act);
                let mut count = seen.get();
                count[0] += u32::from(model.hangs.is_some());
                count[1] += u32::from(model.runs.is_none());
                count[2] += u32::from(model.gap.is_some() && model.runs.is_some());
                count[3] += u32::from(model.owes_head.is_some());
                seen.set(count);
            }
        }
        Ok(())
    });
    run.unwrap();
    // So that this does not go quiet one day.
    let seen = seen.get();
    assert!(seen.iter().all(|count| *count > 50), "{seen:?}");
}
