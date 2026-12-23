//! How much memory a plan and a publish take beside subsystems that hang, each with a head of its own, and how long the
//! rows of all subsystems keep everybody else from writing. It measures; `plan/tests/size.rs` says how the memory is read.
//!
//! The most of eight runs in MB, on Linux and on macOS, in the release build:
//!
//! | | Nobody hangs | One | Three |
//! | --- | --- | --- | --- |
//! | 27,000 points, 12.6 MB of text in a head | 127, 148 | 143, 163 | 174, 180 |
//! | The heaviest draft that is known, 9.4 MB | 190, 238 | 200, 246 | 203, 250 |
//!
//! The rows of 64 subsystems, each with the longest reason, are written in less than 1 ms.

use super::*;
use crate::draft::DraftRef;
use crate::plan::tests::size::{edited_points, edited_rows_with_the_longest_keys};
use crate::publish::MOST_SUBSYSTEMS;
use crate::section::Section;
use crate::tests::lock_time::{shown, since};

const MANY: [&str; 3] = ["a", "b", "c"];

/// So many subsystems, and as many publishes that give one more point another name. Each subsystem hangs with a head of its
/// own of these, or none of them does. Then somebody plans the draft and publishes it without asking them, and one more
/// subsystem takes that.
fn measure((mut site, draft): (Site, DraftRef), many: usize, hang: bool) {
    let mut hands: Vec<_> = MANY[..many].iter().map(|name| part(&site, name)).collect();
    for (at, hand) in hands.iter().enumerate().filter(|_| hang) {
        hand.does(at as u64 + 2, Does::Hangs);
    }
    hands.push(part(&site, "points"));
    let node = node(&site, hands);
    for at in 0..many {
        node.publishes_past_them(&mut site);
        node.settles(&site);
        assert_eq!(node.part(at).is_hanging(), hang);
    }
    let given = lock(&node.applier.work).given.clone();
    let held: Vec<_> = given.iter().filter_map(Weak::upgrade).collect();
    let texts = held
        .iter()
        .map(|it| Section::ALL.map(|section| it.document(section).text().len()));
    let texts: Vec<usize> = texts.map(|it| it.iter().sum()).collect();
    drop(held);
    let publisher = past_the_subsystems(&node.publisher, &site);
    let clock = Clock::system();
    let start = clock.now();
    // Nobody keeps the plan itself for that: its rows would count twice.
    let plan = publisher.plan(draft.id).unwrap().plan.token;
    let planned = since(&clock, start);
    let start = clock.now();
    let published = publisher.publish(&Request {
        plan,
        by: &site.by().actor,
        summary: "Fans renamed",
        operation: None,
    });
    let head = published.unwrap().revision.revision();
    println!(
        "held {texts:?} bytes, plan {planned:?}, publish {:?}",
        since(&clock, start)
    );
    let start = clock.now();
    node.settles(&site);
    println!("given to the others in {:?}", since(&clock, start));
    assert_eq!(node.part(many).runs(), Some(head));
}

#[test]
#[ignore = "it measures"]
fn memory_of_edited_points_beside_nobody_who_hangs() {
    measure(edited_points(), 1, false);
}

#[test]
#[ignore = "it measures"]
fn memory_of_edited_points_beside_one_that_hangs() {
    measure(edited_points(), 1, true);
}

#[test]
#[ignore = "it measures"]
fn memory_of_edited_points_beside_three_that_take() {
    measure(edited_points(), 3, false);
}

#[test]
#[ignore = "it measures"]
fn memory_of_edited_points_beside_three_that_hang() {
    measure(edited_points(), 3, true);
}

#[test]
#[ignore = "it measures"]
fn memory_of_the_longest_keys_beside_nobody_who_hangs() {
    measure(edited_rows_with_the_longest_keys(), 1, false);
}

#[test]
#[ignore = "it measures"]
fn memory_of_the_longest_keys_beside_one_that_hangs() {
    measure(edited_rows_with_the_longest_keys(), 1, true);
}

#[test]
#[ignore = "it measures"]
fn memory_of_the_longest_keys_beside_three_that_take() {
    measure(edited_rows_with_the_longest_keys(), 3, false);
}

#[test]
#[ignore = "it measures"]
fn memory_of_the_longest_keys_beside_three_that_hang() {
    measure(edited_rows_with_the_longest_keys(), 3, true);
}

#[test]
#[ignore = "it measures"]
fn lock_time_of_the_rows_of_the_most_subsystems() {
    let site = site_with(1);
    let node = node(&site, vec![part(&site, "points")]);
    let names: Vec<_> = (0..MOST_SUBSYSTEMS)
        .map(|at| format!("part_{at}"))
        .collect();
    let mut work = lock(&node.applier.work);
    let gap = Gap {
        revision: 2,
        why: NotTaken::Refused("n".repeat(crate::draft::LONGEST_REASON)),
    };
    let clock = Clock::system();
    let times = (0..30).map(|_| {
        let start = clock.now();
        let stored = work.store.change(|change| {
            names.iter().try_for_each(|name| {
                let applied = Applied {
                    subsystem: name.clone().leak(),
                    runs: Some(1),
                    since: SystemTime::UNIX_EPOCH,
                    gap: Some(gap.clone()),
                };
                table::put(change, &applied, None)
            })
        });
        assert_eq!(stored, Ok(()));
        since(&clock, start)
    });
    println!("{}", shown(times.collect()));
}
