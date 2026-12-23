//! That the store never says that a subsystem runs what it does not run, wherever the node stops.

use super::*;

/// The bytes of a page in the log, with what stands before it. The log itself begins with 32 of its own.
const FRAME: u64 = 4096 + 24;

/// Two subsystems, of which the second cannot take the revision 2.
fn hands(site: &Site) -> Vec<Hand> {
    let hands = vec![part(site, "points"), part(site, "drivers")];
    hands[1].does(2, Does::Refuses);
    hands
}

/// The site as it is when the power fails after each page from `start` on.
fn after_each_page(site: &Site, start: u64) -> impl Iterator<Item = Site> + '_ {
    let end = site.folder.length_of_log();
    assert!(
        end > start + FRAME && start % FRAME == 32,
        "{start} to {end}"
    );
    let pages = 0..=(end - start) / FRAME;
    pages.map(move |written| site.on(site.folder.as_after_a_kill(start + written * FRAME)))
}

/// The next start of a site that was left like this.
fn is_finished_by_the_next_start(mut left: Site) {
    let head = left.writer.read(revision::head_record).unwrap().unwrap();
    let head = head.digests.revision();
    let next = node(&left, hands(&left));
    // Nobody is on another revision than the store says, and nobody has lost the one that it goes back to.
    let expected = [Some(head), Some(1)];
    assert_eq!(next.run(), expected);
    let gap = (head == 2).then_some((2, "refused"));
    assert_eq!(next.gaps(), [None, gap]);
}

#[test]
fn a_kill_after_any_page_from_the_publish_to_the_last_row_is_finished_by_the_next_start() {
    let mut site = site_with(1);
    let node = node(&site, hands(&site));
    let start = site.folder.length_of_log();
    assert!(node.publishes(&mut site).is_ok());
    let published = site.folder.length_of_log();
    node.settles(&site);
    let mut seen = Vec::new();
    for left in after_each_page(&site, start) {
        let rows = ["points", "drivers"].map(|name| row(&left.folder.file(), name).unwrap());
        // As long as the publish is not stored whole, nobody runs it.
        if left.folder.length_of_log() <= published {
            assert_eq!(rows.clone().map(Some), [runs(1), runs(1)]);
        }
        assert_eq!(rows[1].revision, Some(1));
        seen.push(rows[0].revision);
        is_finished_by_the_next_start(left);
    }
    seen.dedup();
    assert_eq!(seen, [Some(1), Some(2)]);
}

/// The start itself stops anywhere, and so does the one after it.
#[test]
fn a_kill_after_any_page_of_a_start_leaves_the_next_one_where_to_go_back_to() {
    let mut site = site_with(1);
    drop(node(&site, hands(&site)));
    publish_on(&mut site.writer, Some(1), &documents(&fan("Blower"))).unwrap();
    let start = site.folder.length_of_log();
    drop(node(&site, hands(&site)));
    after_each_page(&site, start).for_each(is_finished_by_the_next_start);
}

/// What a full disk or one that fails does to a row: it is refused, or nobody knows whether it is stored.
fn failures() -> [[String; 2]; 2] {
    let refuses = "\
CREATE TRIGGER refuses BEFORE INSERT ON model_applied BEGIN SELECT RAISE(ABORT, 'no'); END";
    let refused = [refuses, "DROP TRIGGER refuses"].map(str::to_owned);
    [refused, nobody_knows("model_applied")]
}

/// The subsystems run what they run all the same. After a publish nobody waits for the next try.
#[test]
fn what_cannot_be_stored_is_known_all_the_same_and_stored_when_it_can_be() {
    for ([fails, goes], last) in failures().into_iter().zip([2, 3]) {
        let mut site = site_with(1);
        let node = node(&site, vec![part(&site, "points")]);
        by_hand(&site.folder, &fails);
        node.publishes_past_them(&mut site);
        while node.applier.applied()[0].runs != Some(2) {
            node.applier.step();
            node.applier.wait(MOMENT);
        }
        assert_eq!(row(&site.folder.file(), "points"), runs(1));
        assert_eq!(node.applier.step(), Some(TRY_AGAIN));
        by_hand(&site.folder, &goes);
        if last == 2 {
            site.clock.advance(TRY_AGAIN);
        } else {
            node.publishes_past_them(&mut site);
        }
        node.settles(&site);
        assert_eq!(row(&site.folder.file(), "points"), runs(last));
    }
}

/// Otherwise a crash after it would lose what a subsystem goes back to. The store fails when it is open already: at the
/// moment that the subsystem is asked what comes before the change.
#[test]
fn a_start_that_cannot_be_noted_is_refused_and_changes_nothing() {
    for [fails, goes] in failures() {
        let site = site_with(1);
        drop(node(&site, vec![part(&site, "points")]));
        let folder = Arc::new(site.folder.file());
        let breaks = move || {
            let other = Connection::open(&*folder).unwrap();
            other.execute_batch(&fails).unwrap();
        };
        let hand = with(&site, "points", |it| it.declares = Box::new(breaks), |_| {});
        let points = Arc::clone(&hand.part);
        let refused = try_start(&site, vec![hand], HeadBy::ADraft).err();
        assert!(matches!(refused, Some(NotStarted::Store(_))), "{refused:?}");
        assert!(points.given().is_empty());
        by_hand(&site.folder, &goes);
        assert_eq!(row(&site.folder.file(), "points"), runs(1));
    }
}
