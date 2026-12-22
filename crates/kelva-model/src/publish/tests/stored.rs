//! That a publish is on the disk whole or not at all.

use super::*;
use crate::revision::tests::by_hand;

/// The bytes of a page in the log, with what stands before it. The log itself begins with 32 of its own.
const FRAME: u64 = 4096 + 24;

/// The power fails while the change is written, after any number of its pages.
#[test]
fn a_kill_leaves_all_of_a_publish_or_nothing_of_it() {
    let (mut site, draft) = renamed();
    let publisher = willing(&site);
    let planned = publisher.plan(draft).unwrap();
    let (before, old, start) = (
        site.everything(),
        head(&mut site),
        site.folder.length_of_log(),
    );
    assert!(publisher.publishes(&site, &planned).is_ok());
    let (after, new, end) = (
        site.everything(),
        head(&mut site),
        site.folder.length_of_log(),
    );
    let pages = (end - start) / FRAME;
    assert!(pages > 4 && start % FRAME == 32, "{start} to {end}");
    for written in 0..=pages {
        let folder = site.folder.as_after_a_kill(start + written * FRAME);
        let mut left = site.on(folder);
        let expected = if written == pages {
            (&after, &new)
        } else {
            (&before, &old)
        };
        assert!(left.everything() == *expected.0, "{written} of {pages}");
        assert!(head(&mut left) == *expected.1, "{written} of {pages}");
    }
}

/// Each statement of the change in turn is the last one that is done.
#[test]
fn a_publish_of_which_the_store_refuses_a_part_leaves_nothing() {
    for statement in [
        "INSERT ON model_section_document",
        "INSERT ON model_revision",
        "UPDATE ON model_draft",
        "INSERT ON base_journal",
    ] {
        let (mut site, draft) = renamed();
        let publisher = willing(&site);
        let planned = publisher.plan(draft).unwrap();
        let before = (site.everything(), head(&mut site));
        let refuses = format!(
            "CREATE TRIGGER refuses AFTER {statement} BEGIN SELECT RAISE(ABORT, 'no'); END"
        );
        by_hand(&site.folder, &refuses);
        let refused = publisher.publishes(&site, &planned);
        assert!(refused.is_err(), "{statement}");
        assert_eq!((site.everything(), head(&mut site)), before, "{statement}");
        by_hand(&site.folder, "DROP TRIGGER refuses");
        assert!(publisher.publishes(&site, &planned).is_ok(), "{statement}");
    }
}
