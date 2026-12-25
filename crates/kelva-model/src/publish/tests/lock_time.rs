//! How long a publish keeps everybody else from writing to the node store. It measures and checks nothing:
//!
//! ```text
//! cargo test --release -p kelva-model --lib publish::tests::lock_time -- --ignored --nocapture
//! ```
//!
//! What is timed is the whole turn to write, with nobody else at work: the wait for the lock, all of the change, and
//! what the disk needs to have it.

use super::*;
use crate::plan::tests::size::{edited_points, most_points};
use crate::tests::lock_time::{shown, since};

/// Takes the turn to write several times, each on a copy of the site as it was before.
fn measure(name: &str, site: &Site, draft: DraftId) {
    let mut times = Vec::new();
    let mut sizes = Vec::new();
    for _ in 0..30 {
        let copy = site.copy();
        let publisher = willing(&copy);
        let planned = publisher.plan(draft).unwrap();
        let mut store = publisher.store();
        let token = &planned.plan.token;
        let what = store
            .read(|moment| to_publish_of(&RULES, moment, token))
            .unwrap();
        sizes = what.sections.iter().map(|it| it.text().len()).collect();
        let request = Request {
            plan: planned.plan.token,
            by: PublishedBy::Actor(&copy.by().actor),
            summary: "Fans renamed",
            operation: None,
        };
        let by = request.by.publishing().unwrap();
        let clock = Clock::system();
        let start = clock.now();
        let written = publisher.write(&mut store, &request, &by, &what, None);
        times.push(since(&clock, start));
        assert!(written.unwrap().is_some());
    }
    println!(
        "{name}, changed sections of {sizes:?} bytes: {}",
        shown(times)
    );
}

#[test]
#[ignore = "it measures and checks nothing"]
fn lock_time_of_the_large_drafts() {
    let (site, draft) = most_points();
    measure(
        "60,000 changes on a site without a revision",
        &site,
        draft.id,
    );
    let (site, draft) = edited_points();
    measure("24,000 edited points on a head of 27,000", &site, draft.id);
}

/// The sections that nobody changes are not read under the lock, however large they are.
#[test]
#[ignore = "it measures and checks nothing"]
fn lock_time_of_a_role_beside_small_and_large_sections() {
    let (small, _) = renamed();
    let (large, _) = edited_points();
    for (name, mut site) in [
        ("one point", small),
        ("27,000 points and their meanings", large),
    ] {
        let draft = site.open(2);
        let role = json!([["role", "guest", { "rights": [] }]]);
        let draft = site.change(draft, &role).id;
        measure(&format!("a role beside {name}"), &site, draft);
    }
}
