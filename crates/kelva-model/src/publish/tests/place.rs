//! That one plan or publish is at work at a time, and in which order the others come.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use super::*;

/// The other end of a subsystem that answers only what a test gives it. It tells which draft it is asked about.
pub(super) struct Gate {
    pub(super) begun: Receiver<DraftId>,
    pub(super) answer: Sender<Result<(), String>>,
}

pub(super) fn gated(name: &'static str) -> (Arc<dyn Subsystem>, Gate) {
    let (begin, begun) = channel();
    let (answer, answers) = channel();
    let answers = Mutex::new(answers);
    let part = part(name, move |what| {
        // Nobody listens any more when the test has ended.
        let _ = begin.send(what.draft.id);
        answers.lock().unwrap().recv().unwrap_or(Ok(()))
    });
    (part, Gate { begun, answer })
}

/// Waits until so many wait for the place.
pub(super) fn until_waiting(publisher: &Publisher, count: usize) {
    while publisher.place.waiting() != count {
        thread::yield_now();
    }
}

/// Three drafts that each give the point another name.
fn three_drafts() -> (Site, [DraftId; 3]) {
    let (mut site, first) = renamed();
    let [second, third] = [2, 3].map(|number| {
        let draft = site.open(number);
        let name = format!("Fan {number}");
        site.change(draft, &json!([["point", pt(1), { "name": name }]]))
            .id
    });
    (site, [first, second, third])
}

/// Nobody waits for the first plan any more, and it still has the place.
#[test]
fn a_second_plan_waits_until_the_first_one_has_ended_also_when_its_caller_has_gone() {
    let (site, [first, second, _]) = three_drafts();
    let (part, gate) = gated("points");
    let publisher = Arc::new(publisher(&site, vec![part]));
    let its = Arc::clone(&publisher);
    drop(thread::spawn(move || its.plan(first)));
    assert_eq!(gate.begun.recv(), Ok(first));
    let its = Arc::clone(&publisher);
    let other = thread::spawn(move || its.plan(second));
    until_waiting(&publisher, 1);
    assert!(gate.begun.try_recv().is_err());
    gate.answer.send(Ok(())).unwrap();
    assert_eq!(gate.begun.recv(), Ok(second));
    gate.answer.send(Ok(())).unwrap();
    assert!(other.join().unwrap().is_ok());
}

/// The subsystem thinks about the publish, and somebody wants a plan.
#[test]
fn a_plan_waits_until_a_publish_has_ended() {
    let (site, draft) = renamed();
    let planned = willing(&site).plan(draft).unwrap();
    let (part, gate) = gated("points");
    let publisher = publisher(&site, vec![part]);
    let actor = site.by().actor;
    let request = Request {
        plan: planned.plan.token,
        by: PublishedBy::Actor(&actor),
        summary: "Fans renamed",
        operation: None,
    };
    let (is_taken, published, plan) = thread::scope(|scope| {
        let publish = scope.spawn(|| publisher.publish(&request));
        gate.begun.recv().unwrap();
        // Without the place nobody would wait for it, and this would never end.
        let is_taken = publisher.place.is_taken();
        let plan = scope.spawn(|| publisher.plan(draft));
        if is_taken {
            until_waiting(&publisher, 1);
        }
        gate.answer.send(Ok(())).unwrap();
        (is_taken, publish.join().unwrap(), plan.join().unwrap())
    });
    assert!(is_taken && published.is_ok());
    let published = DraftRefused::NotOpen(State::Published(2));
    assert_eq!(plan, Err(Refused::Plan(PlanRefused::Draft(published))));
}

#[test]
fn a_publish_goes_before_the_plans_that_wait_and_those_go_in_the_order_of_arrival() {
    let (site, [first, second, third]) = three_drafts();
    let planned = willing(&site).plan(first).unwrap();
    let (tell, order) = channel();
    let part = part("points", move |what| {
        tell.send(what.draft.id).unwrap();
        Ok(())
    });
    let publisher = publisher(&site, vec![part]);
    let actor = site.by().actor;
    let request = Request {
        plan: planned.plan.token,
        by: PublishedBy::Actor(&actor),
        summary: "Fans renamed",
        operation: None,
    };
    let held = publisher.place.take(Turn::Plan, &publisher.clock).unwrap();
    thread::scope(|scope| {
        for (count, draft) in [(1, third), (2, second)] {
            let publisher = &publisher;
            scope.spawn(move || publisher.plan(draft).unwrap());
            until_waiting(publisher, count);
        }
        scope.spawn(|| publisher.publish(&request).unwrap());
        until_waiting(&publisher, 3);
        drop(held);
    });
    assert_eq!(order.try_iter().collect::<Vec<_>>(), [first, third, second]);
}

#[test]
fn somebody_who_has_waited_8_s_is_refused_and_nobody_before_that() {
    let (site, draft) = renamed();
    let publisher = willing(&site);
    let mut held = Some(
        publisher
            .place
            .take(Turn::Publish, &publisher.clock)
            .unwrap(),
    );
    for (waited, is_refused) in [
        (LONGEST_WAIT, true),
        (LONGEST_WAIT - Duration::from_millis(1), false),
    ] {
        thread::scope(|scope| {
            let plan = scope.spawn(|| publisher.plan(draft));
            until_waiting(&publisher, 1);
            site.clock.advance(waited);
            if !is_refused {
                drop(held.take());
            }
            let refused = plan.join().unwrap().err();
            let expected = Refused::Busy(Busy::WaitedTooLong);
            assert_eq!(refused, is_refused.then_some(expected));
        });
        assert_eq!(publisher.place.waiting(), 0);
    }
}

#[test]
fn only_so_many_plans_wait_and_a_publish_still_has_room() {
    let (site, draft) = renamed();
    let publisher = willing(&site);
    let take = |turn| publisher.place.take(turn, &publisher.clock);
    let held = take(Turn::Plan).unwrap();
    thread::scope(|scope| {
        for _ in 0..MOST_WAITING {
            scope.spawn(|| take(Turn::Plan).map(drop));
        }
        until_waiting(&publisher, MOST_WAITING);
        let refused = publisher.plan(draft).err();
        assert_eq!(refused, Some(Refused::Busy(Busy::TooManyWait)));
        scope.spawn(|| take(Turn::Publish).map(drop));
        until_waiting(&publisher, MOST_WAITING + 1);
        drop(held);
    });
}

#[test]
fn a_panic_gives_the_place_and_the_store_back() {
    let (site, draft) = renamed();
    let publisher = willing(&site);
    let panics = catch_unwind(AssertUnwindSafe(|| {
        let _held = publisher.place.take(Turn::Plan, &publisher.clock);
        let _store = publisher.store();
        panic!("a defect");
    }));
    assert!(panics.is_err());
    assert!(publisher.plan(draft).is_ok());
}
