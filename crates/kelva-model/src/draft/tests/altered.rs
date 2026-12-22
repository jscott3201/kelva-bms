//! A draft that somebody has altered with another program, or of which the disk has lost something. No digest covers it,
//! so whatever the node cannot have written there is refused, and nothing of it is repeated.

use super::*;

/// A site with a draft that has one change, of `pt_1`, after this was done to its file by hand. No check of a table
/// stops it.
fn altered(does: &str) -> (Site, DraftRef) {
    let mut site = Site::new();
    let draft = site.open(1);
    let blower = named("Blower");
    let change = RowChange {
        reason: Some("The label says so"),
        ..point("pt_1", Some(&blower))
    };
    let draft = site.add(draft, &[change]);
    let does = format!("PRAGMA ignore_check_constraints = ON; {does}");
    by_hand(&site.folder, &does);
    (site, draft)
}

/// The text of a person like the one in these tests, with this put for that.
fn person(from: &str, to: &str) -> String {
    let who: kelva_base::id::PersonId = id(9);
    let text = format!(r#"{{"id":"{who}","kind":"person","known":"signed_in","name":"{PERSON}"}}"#);
    assert!(text.contains(from), "{from}");
    text.replace(from, to)
}

const LENGTH: &str = "the length of a text";

#[test]
fn a_draft_that_is_altered_can_be_neither_read_nor_changed() {
    let author = |from, to| format!("author = '{}'", person(from, to));
    let long = |column, bytes| format!("{column} = '{}'", "A".repeat(bytes));
    for (sets, what) in [
        ("state = 'half open'".to_owned(), "state"),
        ("state = 'published'".to_owned(), "state"),
        ("site_revision = 1".to_owned(), "state"),
        (
            "state = 'published', site_revision = -3".to_owned(),
            "site_revision",
        ),
        (
            "state = 'published', site_revision = 0".to_owned(),
            "site_revision",
        ),
        ("revision = 0".to_owned(), "revision"),
        ("revision = -2".to_owned(), "revision"),
        (format!("revision = {}", i64::MIN), "revision"),
        ("title = ''".to_owned(), "title"),
        ("title = 'Ada' || char(10) || 'Example'".to_owned(), "title"),
        (
            "title = 'Ada' || char(8238) || 'Example'".to_owned(),
            "title",
        ),
        ("title = CAST(x'ff' AS TEXT)".to_owned(), "title"),
        (long("title", LONGEST_TEXT + 1), LENGTH),
        (long("state", LONGEST_TEXT + 1), LENGTH),
        (long("author", ActorWords::LONGEST_STORED + 1), LENGTH),
        (format!("author = '{PERSON}'"), "author"),
        (author(r#""kind":"person""#, r#""kind":"ghost""#), "author"),
        (author(PERSON, "Ada\\nExample"), "author"),
        (author(PERSON, ""), "author"),
        ("author = CAST(x'ff' AS TEXT)".to_owned(), "author"),
    ] {
        let (mut site, draft) = altered(&format!("UPDATE model_draft SET {sets}"));
        let refusal = DraftRefused::Altered(what);
        assert_eq!(site.read(id(1)), Err(refusal.clone()), "{sets}");
        assert_eq!(site.page(id(1), 0), Err(refusal.clone()), "{sets}");
        let before = site.everything();
        let blower = named("Blower");
        let add = site.prepared(draft, &[point("pt_2", Some(&blower))]);
        assert_eq!(unprepared(add), refusal, "{sets}");
        assert_eq!(unprepared(site.taking_back(draft, 1)), refusal, "{sets}");
        let discard = discard(draft, &site.by()).unwrap();
        assert_eq!(refused(site.store(&discard)), refusal, "{sets}");
        let done = site.writer.change(|change| publish_as(change, draft));
        assert_eq!(refused(done), refusal, "{sets}");
        assert_eq!(site.everything(), before, "{sets}");
        assert!(!format!("{refusal} {refusal:?}").contains("Ada"));
    }
}

#[test]
fn a_change_that_is_altered_is_not_read() {
    let by = |column, from, to| format!("{column} = '{}'", person(from, to));
    let long = |column, bytes| format!("{column} = '{}'", "A".repeat(bytes));
    let taken_back = "taken_back_utc_us = 1, taken_back_by";
    for (sets, what) in [
        ("record = 'Ada Example'".to_owned(), "record"),
        (long("record", LONGEST_TEXT + 1), LENGTH),
        ("key = ''".to_owned(), "key"),
        ("key = 'Ada' || char(8238)".to_owned(), "key"),
        (long("key", LONGEST_TEXT + 1), LENGTH),
        ("reason = ''".to_owned(), "reason"),
        (
            "reason = 'Ada' || char(10) || 'Example'".to_owned(),
            "reason",
        ),
        ("reason = CAST(x'ff' AS TEXT)".to_owned(), "reason"),
        (long("reason", LONGEST_REASON + 1), LENGTH),
        ("source = 'Ada Example'".to_owned(), "source"),
        (long("source", LONGEST_TEXT + 1), LENGTH),
        (format!("actor = '\"{PERSON}\"'"), "actor"),
        (by("actor", "signed_in", "guessed"), "actor"),
        (by("actor", PERSON, "Ada\u{202e}Example"), "actor"),
        (long("actor", ActorWords::LONGEST_STORED + 1), LENGTH),
        (by(taken_back, r#""kind":"person","#, ""), "taken_back_by"),
        (long(taken_back, ActorWords::LONGEST_STORED + 1), LENGTH),
        // Of these two there is always both or neither.
        (by("taken_back_by", PERSON, PERSON), "taken_back_by"),
        ("taken_back_utc_us = 1".to_owned(), "taken_back_by"),
        ("read_in = 0".to_owned(), "read_in"),
        ("read_in = -1".to_owned(), "read_in"),
        ("ordinal = 0".to_owned(), "ordinal"),
        ("ordinal = -1".to_owned(), "ordinal"),
        ("ordinal = 2".to_owned(), "ordinal"),
        (long("before", LARGEST_CALL + 1), LENGTH),
        (long("after", LONGEST_ROW + 1), LENGTH),
        (format!("before = '\"{PERSON}\"'"), "before"),
        ("after = CAST(x'ff' AS TEXT)".to_owned(), "after"),
    ] {
        let (mut site, _) = altered(&format!("UPDATE model_draft_change SET {sets}"));
        let refusal = DraftRefused::Altered(what);
        assert_eq!(site.page(id(1), 0), Err(refusal.clone()), "{sets}");
        assert!(!format!("{refusal} {refusal:?}").contains("Ada"));
        // The draft itself is as it was.
        assert!(site.read(id(1)).is_ok());
    }
}

/// Not even as what the row was before a later change.
#[test]
fn a_row_that_is_altered_is_not_stored_once_more() {
    let new = named("New");
    for text in [
        "{ not json",
        "[]",
        "\"Ada\"",
        "",
        r#"{"name":null}"#,
        r#"{"name":"Ada","name":"Ada"}"#,
        // They say what a row can say, in a way in which the node does not write it.
        r#"{ "name":"Ada"}"#,
        r#"{"unit":"K","name":"Ada"}"#,
        r#"{"stale_after_ms":1.0}"#,
    ] {
        for column in ["after", "before"] {
            let does = format!("UPDATE model_draft_change SET {column} = '{text}'");
            let (mut site, draft) = altered(&does);
            let refusal = DraftRefused::Altered(column);
            assert_eq!(site.page(id(1), 0), Err(refusal.clone()), "{text}");
            if column == "after" {
                let add = site.prepared(draft, &[point("pt_1", Some(&new))]);
                assert_eq!(unprepared(add), refusal, "{text}");
            }
        }
    }
}

/// A change that is gone would be missing from what somebody reviews, and its number would be given once more.
#[test]
fn a_draft_of_which_a_change_is_gone_is_altered() {
    let new = named("New");
    for gone in [1, 2] {
        let (mut site, draft) = altered("");
        let draft = site.add(draft, &[point("pt_2", None), point("pt_3", Some(&new))]);
        let does = format!("DELETE FROM model_draft_change WHERE ordinal = {gone}");
        by_hand(&site.folder, &does);
        let refusal = DraftRefused::Altered("ordinal");
        for after in 0..4 {
            assert_eq!(site.page(id(1), after), Err(refusal.clone()));
        }
        let add = site.prepared(draft, &[point("pt_4", Some(&new))]);
        assert_eq!(unprepared(add), refusal);
        // It can still be given up.
        site.discard(draft);
    }
}

/// No digest says that somebody has altered it, and every one that fits into the column is a time.
#[test]
fn a_time_far_from_any_that_the_node_wrote_is_read_as_it_is() {
    for micros in [i64::MIN, -1, 0, i64::MAX] {
        let does = format!(
            "UPDATE model_draft SET opened_utc_us = {micros}; \
             UPDATE model_draft_change SET at_utc_us = {micros}"
        );
        let (mut site, _) = altered(&does);
        let far = Duration::from_micros(micros.unsigned_abs());
        let time = if micros < 0 {
            UNIX_EPOCH.checked_sub(far)
        } else {
            UNIX_EPOCH.checked_add(far)
        };
        assert_eq!(Some(site.read(id(1)).unwrap().opened_at), time);
        assert_eq!(Some(site.changes(id(1))[0].at), time);
    }
}
