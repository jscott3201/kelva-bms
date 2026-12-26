//! What is right and what is wrong of a value, by the numbers of the changes alone.

use proptest::collection::vec;
use proptest::prelude::*;
use serde_json::json;

use super::*;

const SEED: u32 = 7;

/// A device with two points, each of which goes up and down between `places` values. Both are read by subscription.
fn mix(places: u32) -> Mix {
    let class = json!({
        "name": "levels", "points": 2, "object": "analog-input", "units": "percent", "change_every_seconds": 60,
        "low": 0, "high": places - 1, "change": 1, "read_by": "cov", "read_every_seconds": 300,
    });
    let file = json!({ "$schema": "mix.schema.json", "note": "", "classes": [class] });
    Mix::read(file.to_string().as_bytes()).unwrap()
}

/// What both points begin with, and the first 400 changes, each with its point.
fn changes(mix: &Mix) -> (Vec<PropertyValue>, Vec<(usize, PropertyValue)>) {
    let plan = Plan::new(mix, SEED, 0);
    let first = plan.values().map(|it| on_the_wire(it.2)).collect();
    let change = |it: kelva_bench_load::plan::Change| (it.point as usize, on_the_wire(it.value));
    (first, plan.take(400).map(change).collect())
}

/// What the first point is after each number of changes, and the numbers of those that are its own.
fn first_point(mix: &Mix) -> (Vec<PropertyValue>, Vec<u64>) {
    let (first, changes) = changes(mix);
    let (mut was, mut own) = (vec![first[0].clone()], Vec::new());
    for (number, (point, value)) in (1..).zip(changes) {
        let before = was[number as usize - 1].clone();
        own.extend((point == 0).then_some(number));
        was.push(if point == 0 { value } else { before });
    }
    (was, own)
}

fn nothing(mix: &Mix) -> Seen {
    Seen::nothing(mix, SEED, 0).unwrap()
}

#[test]
fn an_answer_is_right_if_the_point_was_that_at_some_time_from_the_request_to_the_answer() {
    let mix = mix(5);
    let (was, _) = first_point(&mix);
    let mut counts = [0, 0];
    for made in 0..=20 {
        for begun in made..=20 {
            for value in (0..5).map(|it| PropertyValue::Real(it as f32)) {
                let is_right = was[made..=begun].contains(&value);
                let read = nothing(&mix).read(0, &value, made as u64, begun as u64);
                assert_eq!(read.is_ok(), is_right, "{value:?} from {made} to {begun}");
                counts[usize::from(is_right)] += 1;
            }
        }
    }
    assert!(counts.iter().all(|count| *count > 200), "{counts:?}");
}

/// A point with two values has each of them every other time. The answer has the first value and comes when the point
/// has that again, and the notification of the change in between is looked at only after the subscription was renewed.
#[test]
fn a_value_that_comes_again_proves_no_more_than_the_earliest_time_that_it_can_be_from() {
    let mix = mix(2);
    let (was, own) = first_point(&mix);
    let mut seen = nothing(&mix);
    seen.read(0, &was[0], 0, own[1]).unwrap();
    seen.subscribes(0);
    seen.told(0, &was[own[0] as usize], own[1]).unwrap();
}

/// The first subscription is asked for at the beginning, and renewed when `read` changes are made.
#[test]
fn a_notification_is_right_from_what_was_read_before_the_renewal_to_what_is_begun_and_else_wrong() {
    let mix = mix(50);
    let (was, _) = first_point(&mix);
    let mut before = 0;
    for (read, begun) in [(0, 10), (30, 30), (30, 60), (200, 230)] {
        let mut wrong = 0;
        for value in (0..50).map(|it| PropertyValue::Real(it as f32)) {
            let mut seen = nothing(&mix);
            for made in [0, read] {
                seen.read(0, &was[made], made as u64, made as u64).unwrap();
                seen.subscribes(0);
            }
            let is_right = was[read..=begun].contains(&value);
            let told = seen.told(0, &value, begun as u64);
            assert_eq!(told.is_ok(), is_right, "{value:?} from {read} to {begun}");
            wrong += usize::from(!is_right);
            before += usize::from(!is_right && was[..read].contains(&value));
        }
        assert!((1..50).contains(&wrong));
    }
    assert!(
        before > 0,
        "no value that the point had only before the renewal"
    );
}

#[test]
fn a_change_seen_is_a_value_that_is_not_the_one_before_it_whether_it_was_read_or_told() {
    let mix = mix(5);
    let (was, own) = first_point(&mix);
    let mut seen = nothing(&mix);
    seen.read(0, &was[0], 0, 0).unwrap();
    seen.subscribes(0);
    // What answers the subscription is what was read.
    seen.told(0, &was[0], 0).unwrap();
    assert_eq!(seen.points()[0].changes, 0);
    for (count, change) in (1..).zip(&own[..20]) {
        let value = &was[*change as usize];
        seen.told(0, value, *change).unwrap();
        seen.read(0, value, *change, *change).unwrap();
        assert_eq!(seen.points()[0].changes, count);
    }
}

#[test]
fn what_is_told_late_is_silent_and_what_is_read_only_before_the_last_change_is_unread() {
    let mix = mix(5);
    let (was, own) = first_point(&mix);
    let (last, second) = (own[0], &changes(&mix).0[1]);
    let mut seen = nothing(&mix);
    let all: Vec<_> = seen.points().iter().map(|it| it.object).collect();
    for (point, value) in [&was[0], second].into_iter().enumerate() {
        for _ in 0..2 {
            assert_eq!(seen.unread(0), all[point..]);
            seen.read(point, value, 0, 0).unwrap();
        }
        assert_eq!(seen.silent(0), all[point..]);
        seen.subscribes(point);
        seen.told(point, value, 0).unwrap();
    }
    assert_eq!((seen.unread(0), seen.silent(0)), (vec![], vec![]));
    let value = &was[last as usize];
    assert!(seen.unread(last) == all && seen.silent(last).contains(&all[0]));
    // One of the value before the last change tells nothing of the last one.
    seen.told(0, &was[0], last).unwrap();
    assert!(seen.silent(last).contains(&all[0]));
    seen.told(0, value, last).unwrap();
    seen.read(0, value, last, last).unwrap();
    assert!(!seen.unread(last).contains(&all[0]) && !seen.silent(last).contains(&all[0]));
}

#[test]
fn of_the_mistakes_of_a_point_the_first_is_told_and_no_terminal_obeys_it() {
    let mut seen = nothing(&mix(5));
    let odd = PropertyValue::CharacterString("\u{1b}[2J".repeat(100));
    let why = seen.read(1, &odd, 0, 0).unwrap_err();
    let object = seen.points()[1].object;
    assert!(
        why.starts_with(&format!("{object}: the reader got CharacterString(")),
        "{why}"
    );
    assert!(!why.contains('\u{1b}') && why.len() < 250, "{why}");
    let again = (seen.read(1, &odd, 0, 0), seen.trouble(1, "another"));
    assert_eq!(again, (Ok(()), Ok(())));
    assert!(seen.trouble(0, "another").is_err());
}

/// What the reader gets, in the order in which the device's socket sent it.
#[derive(Debug)]
enum Frame {
    Told(usize, PropertyValue),
    Subscribed,
    Answer(Vec<PropertyValue>),
}

/// What the reader waits for.
#[derive(Clone, Copy, PartialEq)]
enum Waits {
    No,
    ForSubscription,
    ForAnswer { made: u64 },
}

/// A device and a reader that go on in small steps, in whatever order the test wants: the task that changes the points,
/// the one that answers requests, and the reader, which looks at a frame when it comes to it.
struct Model {
    changes: std::vec::IntoIter<(usize, PropertyValue)>,
    is: Vec<PropertyValue>,
    /// The value that each subscription compares the next one with.
    known: [Option<PropertyValue>; 2],
    begun: u64,
    made: u64,
    /// The change that is being made, and whether the point has it.
    change: Option<(usize, PropertyValue, bool)>,
    /// The subscription that was asked for, and whether it was granted.
    subscribes: Option<(usize, bool)>,
    /// What answers it, which is not sent yet. It can wait while another request is answered.
    now: Option<(usize, PropertyValue)>,
    is_asked: bool,
    wire: VecDeque<Frame>,
    waits: Waits,
    /// How often one was asked for, for the first point and the second in turn.
    subscriptions: usize,
    seen: Seen,
}

impl Model {
    fn new(mix: &Mix) -> Self {
        let (is, changes) = changes(mix);
        let mut model = Self {
            changes: changes.into_iter(),
            is,
            known: [None, None],
            begun: 0,
            made: 0,
            change: None,
            subscribes: None,
            now: None,
            is_asked: false,
            wire: VecDeque::new(),
            waits: Waits::No,
            subscriptions: 0,
            seen: nothing(mix),
        };
        model.reads();
        model
    }

    /// The task that changes the points: it counts, writes, tells the subscriber, and counts again.
    fn change(&mut self) {
        let Some((point, value, is_written)) = self.change.take() else {
            let (point, value) = self.changes.next().unwrap();
            self.begun += 1;
            self.change = Some((point, value, false));
            return;
        };
        if !is_written {
            self.is[point] = value.clone();
            self.change = Some((point, value, true));
            return;
        }
        let known = &mut self.known[point];
        if known.as_ref().is_some_and(|known| *known != value) {
            *known = Some(value.clone());
            self.wire.push_back(Frame::Told(point, value));
        }
        self.made += 1;
    }

    /// The tasks that answer requests.
    fn answer(&mut self) {
        if std::mem::take(&mut self.is_asked) {
            self.wire.push_back(Frame::Answer(self.is.clone()));
        } else if let Some((point, value)) = self.now.take() {
            self.wire.push_back(Frame::Told(point, value));
        } else if let Some((point, is_granted)) = self.subscribes.take() {
            if is_granted {
                self.known[point] = Some(self.is[point].clone());
                self.now = Some((point, self.is[point].clone()));
            } else {
                self.wire.push_back(Frame::Subscribed);
                self.subscribes = Some((point, true));
            }
        }
    }

    /// Looks at the next frame. When that is an answer, up to `more` notifications behind it may have come too, and
    /// are looked at before it.
    fn look(&mut self, more: usize) -> Result<(), String> {
        match self.wire.pop_front() {
            Some(Frame::Told(point, value)) => return self.seen.told(point, &value, self.begun),
            Some(Frame::Subscribed) => self.waits = Waits::No,
            Some(Frame::Answer(values)) => {
                let Waits::ForAnswer { made } = self.waits else {
                    panic!("nobody asked");
                };
                let begun = self.begun;
                for _ in 0..more {
                    if let Some(Frame::Told(..)) = self.wire.front() {
                        self.look(0)?;
                    }
                }
                for (point, value) in values.iter().enumerate() {
                    self.seen.read(point, value, made, begun)?;
                }
                self.waits = Waits::No;
            }
            None => {}
        }
        Ok(())
    }

    fn reads(&mut self) {
        self.waits = Waits::ForAnswer { made: self.made };
        self.is_asked = true;
    }

    fn step(&mut self, choice: u8) -> Result<(), String> {
        match (choice % 10, self.waits) {
            (0..=2, _) => self.change(),
            (3..=5, _) => self.answer(),
            // The reader renews long after the last time, so nothing of that is left.
            (6, Waits::No) if self.now.is_none() && self.subscribes.is_none() => {
                let point = self.subscriptions % 2;
                self.subscriptions += 1;
                self.seen.subscribes(point);
                self.subscribes = Some((point, false));
                self.waits = Waits::ForSubscription;
            }
            (7, Waits::No) => self.reads(),
            (choice, _) => return self.look(choice.into()),
        }
        Ok(())
    }

    /// The change that is being made is made, the reader reads once more, and nothing is left on its way.
    fn end(&mut self) -> Result<(), String> {
        while self.change.is_some() {
            self.change();
        }
        let is_left =
            |it: &Self| it.now.is_some() || it.subscribes.is_some() || !it.wire.is_empty();
        for is_last in [false, true] {
            while self.waits != Waits::No || is_left(self) {
                self.answer();
                self.look(1)?;
            }
            if !is_last {
                self.reads();
            }
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 3000, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn nothing_that_a_right_device_sends_is_wrong_in_whatever_order_things_happen(
        places in 2..6_u32,
        choices in vec(any::<u8>(), 0..300),
    ) {
        let mut model = Model::new(&mix(places));
        for choice in choices {
            prop_assert_eq!(model.step(choice), Ok(()));
        }
        prop_assert_eq!(model.end(), Ok(()));
        let silent = model.seen.silent(model.made);
        prop_assert_eq!(silent.len(), 2_usize.saturating_sub(model.subscriptions), "{:?}", silent);
        // The first read and the last one are two.
        prop_assert_eq!(model.seen.unread(model.made), vec![]);
    }
}
