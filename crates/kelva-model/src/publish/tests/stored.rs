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
        "INSERT ON model_section_part",
        "INSERT ON model_revision",
        "INSERT ON model_revision_part",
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

/// Makes the last step of a change fail that writes a row into `table`, and SQLite does not say how far it came: a row
/// leads to none, which is looked at only then. The second one puts that right.
pub(crate) fn nobody_knows(table: &str) -> [String; 2] {
    let fails = format!(
        "\
CREATE TABLE there (id INTEGER PRIMARY KEY);
CREATE TABLE leads (id INTEGER REFERENCES there (id) DEFERRABLE INITIALLY DEFERRED);
CREATE TRIGGER late AFTER INSERT ON {table} BEGIN INSERT INTO leads VALUES (1); END"
    );
    let goes = "DROP TRIGGER late; DROP TABLE leads; DROP TABLE there";
    [fails, goes.to_owned()]
}

#[test]
fn a_publish_of_which_nobody_knows_says_so_and_is_not_tried_again() {
    let (mut site, draft) = renamed();
    let publisher = willing(&site);
    let planned = publisher.plan(draft).unwrap();
    let before = site.everything();
    let [fails, goes] = nobody_knows("model_revision");
    by_hand(&site.folder, &fails);
    let refused = publisher.publishes(&site, &planned);
    assert!(matches!(refused, Err(Refused::NotKnown(_))), "{refused:?}");
    by_hand(&site.folder, &goes);
    assert_eq!(site.everything(), before);
    // Whoever asks again gets it published, once.
    assert!(publisher.publishes(&site, &planned).is_ok());
    assert_eq!(state(&mut site, draft), State::Published(2));
}
