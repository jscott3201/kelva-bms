//! That a subsystem has a say in what is published, and a time to say it.

use std::sync::mpsc::channel;
use std::thread;

use kelva_base::supervision::dying::die_again;

use super::place::{gated, until_waiting};
use super::*;
use crate::draft::LONGEST_REASON;

/// What the first subsystem has answered.
fn first(answers: Option<Vec<Answer>>) -> Result<(), NotReady> {
    answers.unwrap().swap_remove(0).answer
}

#[test]
fn a_refused_prepare_publishes_nothing_and_names_the_subsystem() {
    let (mut site, draft) = renamed();
    let no = part("drivers", |_| {
        Err("the port \"MSTP 1\"\nis in use".to_owned())
    });
    let publisher = publisher(&site, vec![part("points", |_| Ok(())), no]);
    let planned = publisher.plan(draft).unwrap();
    let before = site.everything();
    let refused = publisher.publishes(&site, &planned).unwrap_err();
    let expected = "the node cannot take the change:\n  drivers: the port \"MSTP 1\"\\nis in use";
    assert_eq!(refused.to_string(), expected);
    // The debug form goes into the log, and the reason can say what somebody has written.
    let shown = format!("{refused:?} {:?}", planned.answers);
    assert!(
        shown.contains("Refused") && !shown.contains("MSTP"),
        "{shown}"
    );
    assert_eq!(site.everything(), before);
    assert_eq!(state(&mut site, draft), State::Open);
}

#[test]
fn a_reason_is_one_line_and_not_longer_than_a_reason_may_be() {
    let long = "\u{e9}".repeat(LONGEST_REASON);
    let cut = "\u{e9}".repeat(LONGEST_REASON / 2);
    for (reason, shown) in [
        ("no \u{202e}room", "no \\u{202e}room"),
        (" \n", "it has not said why"),
        ("", "it has not said why"),
        (&long, &cut),
    ] {
        assert_eq!(super::super::prepare::cleaned(reason), shown);
    }
}

/// Each needs 3 s, and both together have 5 s.
#[test]
fn all_subsystems_are_asked_at_the_same_time() {
    let (mut site, draft) = renamed();
    let (parts, gates): (Vec<_>, Vec<_>) = ["points", "drivers"].map(gated).into_iter().unzip();
    let planned = willing(&site).plan(draft).unwrap();
    let (publisher, actor) = (publisher(&site, parts), site.by().actor);
    let clock = &site.clock;
    let published = thread::scope(|scope| {
        let publish = scope.spawn(|| {
            publisher.publish(&Request {
                plan: planned.plan.token,
                by: PublishedBy::Actor(&actor),
                summary: "Fans renamed",
                operation: None,
            })
        });
        // Both have begun before one of them answers.
        gates
            .iter()
            .for_each(|gate| assert_eq!(gate.begun.recv(), Ok(draft)));
        clock.advance(Duration::from_secs(3));
        gates
            .iter()
            .for_each(|gate| gate.answer.send(Ok(())).unwrap());
        publish.join().unwrap()
    });
    assert_eq!(published.unwrap().prepared.unwrap().len(), 2);
    assert_eq!(head(&mut site).0.revision, 2);
}

/// The next plan waits behind the one that hangs, and asks everybody else. A late yes counts for neither of them.
#[test]
fn a_subsystem_that_does_not_answer_is_a_refusal_and_the_next_plan_goes_on() {
    let (mut site, draft) = renamed();
    let (part, gate) = gated("points");
    let publisher = publisher(&site, vec![part]);
    let clock = &site.clock;
    let asks = || first(publisher.plan(draft).unwrap().answers);
    let next = thread::scope(|scope| {
        let hangs = scope.spawn(asks);
        gate.begun.recv().unwrap();
        let next = scope.spawn(asks);
        until_waiting(&publisher, 1);
        clock.advance(LONGEST_PREPARE);
        assert_eq!(hangs.join().unwrap(), Err(NotReady::Silent));
        next.join().unwrap()
    });
    assert_eq!(next, Err(NotReady::StillSilent));
    // It has one thread, however often somebody asks.
    assert!(gate.begun.try_recv().is_err());

    // The answer to the first question comes while the next one is open.
    gate.answer.send(Ok(())).unwrap();
    while publisher.subsystems.as_ref().unwrap()[0].is_at_work() {
        thread::yield_now();
    }
    let no = "no room".to_owned();
    gate.answer.send(Err(no.clone())).unwrap();
    assert_eq!(asks(), Err(NotReady::Refused(no)));
    assert_eq!(head(&mut site).0.revision, 1);
}

/// It says yes, and the time is over by then.
#[test]
fn a_late_yes_publishes_nothing() {
    let (mut site, draft) = renamed();
    let planned = willing(&site).plan(draft).unwrap();
    let clock = site.clock.clone();
    let late = part("points", move |_| {
        clock.advance(LONGEST_PREPARE);
        Ok(())
    });
    let refused = publisher(&site, vec![late]).publishes(&site, &planned);
    let answer = Answer {
        subsystem: "points",
        answer: Err(NotReady::Silent),
    };
    assert_eq!(refused, Err(Refused::NotReady(vec![answer])));
    assert_eq!(head(&mut site).0.revision, 1);
}

/// The head moves in the same section or in another one while the first round is asked, and each of the two takes this long.
#[test]
fn both_rounds_of_a_publish_have_5_s_together() {
    let pump = ("point", pt(2), json!({ "name": "Pump" }));
    let meaning = ("point_meaning", pt(1), json!({ "class": "Fan" }));
    for ((record, key, row), seconds, is_published) in [
        (pump, 3, false),
        (meaning.clone(), 3, false),
        (meaning, 2, true),
    ] {
        let (mut site, draft) = renamed();
        let planned = willing(&site).plan(draft).unwrap();
        let takes = || {
            let clock = site.clock.clone();
            move || clock.advance(Duration::from_secs(seconds))
        };
        let (one, two) = (takes(), takes());
        let mut theirs = fan();
        theirs[record][key] = row;
        let publishes = publishes(&site, theirs);
        let does: Vec<Does> = vec![
            Box::new(move || {
                publishes();
                one();
            }),
            Box::new(two),
        ];
        let (part, asked) = meanwhile(does);
        let published = publisher(&site, vec![part]).publishes(&site, &planned);
        let silent = Answer {
            subsystem: "points",
            answer: Err(NotReady::Silent),
        };
        let expected = if is_published {
            Ok(3)
        } else {
            Err(Refused::NotReady(vec![silent]))
        };
        let published = published.map(|it| it.revision.revision());
        assert_eq!(published, expected, "{record} {seconds}");
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert_eq!(head(&mut site).0.revision, 2 + u64::from(is_published));
    }
}

#[test]
fn a_panic_in_a_subsystem_is_a_refusal() {
    let (mut site, draft) = renamed();
    let publisher = publisher(&site, vec![part("points", |_| panic!("a defect"))]);
    let planned = publisher.plan(draft).unwrap();
    assert_eq!(first(planned.answers.clone()), Err(NotReady::Failed));
    let refused = publisher.publishes(&site, &planned);
    assert!(matches!(refused, Err(Refused::NotReady(_))), "{refused:?}");
    assert_eq!(head(&mut site).0.revision, 1);
}

/// It has no thread any more that could hang.
#[test]
fn a_subsystem_that_has_panicked_is_asked_again() {
    let (site, draft) = renamed();
    let is_first = AtomicUsize::new(0);
    let once = part("points", move |_| {
        assert!(is_first.fetch_add(1, Ordering::SeqCst) > 0, "a defect");
        Ok(())
    });
    let publisher = publisher(&site, vec![once]);
    let answers = [(); 2].map(|()| first(publisher.plan(draft).unwrap().answers));
    assert_eq!(answers, [Err(NotReady::Failed), Ok(())]);
}

/// The system gives the node no thread for it.
#[test]
fn a_subsystem_that_could_not_be_asked_has_not_said_yes_and_is_asked_again() {
    let (mut site, draft) = renamed();
    let what = site.writer.read(|moment| plan_of(&RULES, moment, draft));
    let what = Arc::new(what.unwrap().1.unwrap());
    let these = [Asked::of(part("points", |_| Ok(())))];
    let (clock, mut left) = (site.clock.clock(), LONGEST_PREPARE);
    let refuses = first(Some(ask(&these, &what, &clock, &mut left, |_, _| false)));
    assert_eq!(refuses, Err(NotReady::NotAsked));
    let asks = first(Some(ask(&these, &what, &clock, &mut left, start)));
    assert_eq!(asks, Ok(()));
}

/// It is asked and given revisions on such a thread, and nobody has that once it runs.
#[test]
fn a_thread_for_a_subsystem_that_dies_of_what_panics_again_ends_no_process() {
    let (tells, is_gone) = channel();
    assert!(start("dies".to_owned(), Box::new(|| die_again(tells))));
    is_gone.recv_timeout(Duration::from_secs(30)).unwrap();
}

/// The time is real here, so that a panic which takes the answer along ends as a silence.
#[test]
fn a_subsystem_that_dies_of_what_panics_again_while_it_is_asked_has_failed() {
    let (mut site, draft) = renamed();
    let what = site.writer.read(|moment| plan_of(&RULES, moment, draft));
    let what = Arc::new(what.unwrap().1.unwrap());
    let (tells, is_gone) = channel();
    let these = [Asked::of(part("points", move |_| die_again(tells.clone())))];
    let (clock, mut left) = (Clock::system(), Duration::from_secs(30));
    let answers = ask(&these, &what, &clock, &mut left, start);
    assert_eq!(first(Some(answers)), Err(NotReady::Failed));
    is_gone.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(!these[0].is_at_work());
}
