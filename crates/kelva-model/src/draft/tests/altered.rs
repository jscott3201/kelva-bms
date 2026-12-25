//! A draft that somebody has altered with another program, or of which the disk has lost something. No digest covers it,
//! so whatever the node cannot have written there is refused, and nothing of it is repeated.

use super::*;
use crate::draft::filling::FilledBy;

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
    by_hand(&site.folder, &damage(does));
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

/// The last revision of an open draft: the opening, and each change made and taken back.
const LAST: usize = 1 + 2 * MOST_IN_A_DRAFT;

/// The mark of a draft that is being filled, with these in the place of what the node writes.
fn mark(code: &str, [first, last, changes]: [&str; 3]) -> String {
    format!(
        "filling = {code}, filling_first = {first}, filling_last = {last}, filling_changes = {changes}"
    )
}

#[test]
fn a_draft_that_is_altered_can_be_neither_read_nor_changed() {
    let author = |from, to| format!("author = '{}'", person(from, to));
    let by = |from, to| format!("discarded_by = '{}'", person(from, to));
    let ended = "state = 'discarded', discarded_utc_us = 1";
    let by_both = format!("discarded_utc_us = 1, {}", by(PERSON, PERSON));
    let long = |column, bytes| format!("{column} = '{}'", "A".repeat(bytes));
    for (sets, what) in [
        ("state = 'half open'".to_owned(), "state"),
        ("state = 'published'".to_owned(), "state"),
        ("site_revision = 1".to_owned(), "state"),
        // Who gave it up and when are there together, and only then.
        ("state = 'discarded'".to_owned(), "state"),
        (by_both.clone(), "state"),
        (
            format!("state = 'published', site_revision = 1, {by_both}"),
            "state",
        ),
        (
            "state = 'discarded', discarded_utc_us = 1".to_owned(),
            "discarded_by",
        ),
        (
            format!("state = 'discarded', {}", by(PERSON, PERSON)),
            "discarded_by",
        ),
        ("discarded_utc_us = 1".to_owned(), "discarded_by"),
        (
            format!("{ended}, {}", by("signed_in", "guessed")),
            "discarded_by",
        ),
        (
            format!("{ended}, {}", by(PERSON, "Ada\u{202e}Example")),
            "discarded_by",
        ),
        (
            format!("{ended}, discarded_by = '\"{PERSON}\"'"),
            "discarded_by",
        ),
        (
            format!(
                "{ended}, {}",
                long("discarded_by", ActorWords::LONGEST_STORED + 1)
            ),
            LENGTH,
        ),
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
        (format!("revision = {}", i64::MAX), "revision"),
        (format!("revision = {}", LAST + 1), "revision"),
        (
            format!("{ended}, {}, revision = {}", by(PERSON, PERSON), LAST + 2),
            "revision",
        ),
        (
            format!(
                "state = 'published', site_revision = 1, revision = {}",
                LAST + 2
            ),
            "revision",
        ),
        // The index has another one.
        (format!("id = '{}'", text_id::<kind::Draft>(2)), "id"),
        ("title = NULL".to_owned(), "title"),
        ("author = NULL".to_owned(), "author"),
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
        // The mark of a draft that is being filled is there whole or not at all.
        ("filling = 'rollback'".to_owned(), "filling"),
        (mark("NULL", ["1", "2", "3"]), "filling"),
        (mark("'rollback'", ["NULL", "2", "3"]), "filling"),
        (mark("'rollback'", ["1", "NULL", "3"]), "filling"),
        (mark("'rollback'", ["1", "2", "NULL"]), "filling"),
        (mark("'Ada'", ["1", "2", "3"]), "filling"),
        (mark("CAST(x'ff' AS TEXT)", ["1", "2", "3"]), "filling"),
        (mark("'rollback'", ["2", "1", "3"]), "filling"),
        (mark("'rollback'", ["0", "2", "3"]), "filling_first"),
        (mark("'rollback'", ["1", "-2", "3"]), "filling_last"),
        (mark("'rollback'", ["1", "2", "0"]), "filling_changes"),
        (mark("'rollback'", ["1", "2", "60001"]), "filling"),
        (
            mark("'node_file'", ["NULL", "NULL", "0"]),
            "filling_changes",
        ),
        (mark("'node_file'", ["NULL", "NULL", "60001"]), "filling"),
        (mark("'Node file'", ["NULL", "NULL", "3"]), "filling"),
        (long("filling", LONGEST_TEXT + 1), LENGTH),
        (
            format!(
                "state = 'published', site_revision = 1, {}",
                mark("'rollback'", ["1", "2", "1"])
            ),
            "filling",
        ),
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
fn a_draft_with_the_last_revision_that_there_can_be_is_read_before_and_after_its_end() {
    let ends: [fn(&mut Site, DraftRef); 2] = [
        |site, at| {
            site.discard(at);
        },
        |site, at| {
            let published = site.writer.change(|change| publish_as(change, at));
            assert!(published.is_ok());
        },
    ];
    for (ends, state) in ends
        .into_iter()
        .zip([State::Discarded, State::Published(2)])
    {
        let (mut site, _) = altered(&format!("UPDATE model_draft SET revision = {LAST}"));
        let at = site.read(id(1)).unwrap().at;
        ends(&mut site, at);
        let found = site.read(id(1)).unwrap();
        assert_eq!((found.at.revision, found.state), (LAST as u64 + 1, state));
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
        let (mut site, draft) = altered(&format!("UPDATE model_draft_change SET {sets}"));
        let refusal = DraftRefused::Altered(what);
        assert_eq!(site.page(id(1), 0), Err(refusal.clone()), "{sets}");
        // These are looked at before anything of the draft is.
        if [LENGTH, "ordinal"].contains(&what) {
            assert_eq!(unprepared(site.taking_back(draft, 1)), refusal, "{sets}");
        }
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

/// It could be the row that somebody changes now, and what the draft has made of that one would be lost.
#[test]
fn a_draft_with_a_change_of_a_row_that_nobody_can_name_takes_no_other_change() {
    let (mut site, draft) = altered("UPDATE model_draft_change SET key = CAST(x'ff' AS TEXT)");
    let pump = named("Second pump");
    let refused = unprepared(site.prepared(draft, &[point("pt_2", Some(&pump))]));
    assert_eq!(refused, DraftRefused::Altered("key"));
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
            assert_eq!(unprepared(site.taking_back(draft, after)), refusal);
        }
        let add = site.prepared(draft, &[point("pt_4", Some(&new))]);
        assert_eq!(unprepared(add), refusal);
        // It can still be given up.
        site.discard(draft);
    }
}

/// Each change alone has no more than one may have, and all of them together have more than a draft takes.
#[test]
fn a_draft_with_more_than_a_draft_can_have_is_altered() {
    // The bytes of each of 300 changes, and what is left over for the second one.
    let (each, rest) = (LARGEST_DRAFT / 300, LARGEST_DRAFT % 300);
    let bytes = [100, 5_000, each - 9 - 5_100];
    let more = "UPDATE model_draft_change SET before = CAST(zeroblob(octet_length(before)";
    for (count, bytes, up_to_the_bound, one_more, what) in [
        (
            MOST_IN_A_DRAFT,
            [1, 0, 2],
            String::new(),
            "INSERT INTO model_draft_change (draft, ordinal, at_utc_us, actor, source, record, key, after) \
             SELECT draft, max(ordinal) + 1, 0, actor, source, record, key, after FROM model_draft_change"
                .to_owned(),
            "the number of the changes",
        ),
        (
            300,
            bytes,
            format!("{more} + {rest}) AS TEXT) WHERE ordinal = 2"),
            format!("{more} + 1) AS TEXT) WHERE ordinal = 2"),
            "the size of all changes together",
        ),
    ] {
        let mut site = Site::new();
        let draft = site.open(1);
        super::bounds::fill(&site, draft, count, bytes);
        by_hand(&site.folder, &up_to_the_bound);
        assert!(site.taking_back(draft, 1).is_ok(), "{what}");
        by_hand(&site.folder, &one_more);
        let refusal = DraftRefused::Altered(what);
        assert_eq!(unprepared(site.taking_back(draft, 1)), refusal);
        assert_eq!(site.page(id(1), 0), Err(refusal.clone()));
        let add = site.prepared(draft, &[point("pt_1", None)]);
        assert_eq!(unprepared(add), refusal);
        // It can still be given up.
        site.discard(draft);
    }
}

/// Whoever writes to the file with this node's tables in it, and does not turn their checks off.
#[test]
fn the_store_itself_takes_no_draft_that_contradicts_itself() {
    let mut site = Site::new();
    let (one, _) = (site.open(1), site.open(2));
    let done = site.writer.change(|change| publish_as(change, one));
    assert!(done.is_ok());
    let other = Connection::open(site.folder.file()).unwrap();
    let before = site.everything();
    for sets in [
        "state = 'discarded'",
        "state = 'discarded', discarded_utc_us = 1",
        "state = 'discarded', discarded_by = 'x'",
        "discarded_utc_us = 1",
        "discarded_by = 'x'",
        "discarded_utc_us = 1, discarded_by = 'x'",
        "state = 'published'",
        "site_revision = 3",
        "filling = 'rollback'",
        "filling_first = 1",
        "filling_last = 1",
        "filling_changes = 1",
        &mark("'Ada'", ["1", "2", "3"]),
        &mark("'rollback'", ["NULL", "2", "3"]),
        &mark("'rollback'", ["2", "1", "3"]),
        &mark("'rollback'", ["0", "2", "3"]),
        &mark("'rollback'", ["1", "2", "0"]),
        // Nobody publishes one that is not whole.
        &format!(
            "state = 'published', site_revision = 3, {}",
            mark("'rollback'", ["1", "2", "3"])
        ),
        // The other one is that already.
        "state = 'published', site_revision = 2",
    ] {
        let does = format!("UPDATE model_draft SET {sets} WHERE id = ?");
        let id: DraftId = id(2);
        let refused = other.execute(&does, [id.to_string()]).unwrap_err();
        let code = refused.sqlite_error_code();
        assert_eq!(
            code,
            Some(rusqlite::ErrorCode::ConstraintViolation),
            "{sets}"
        );
    }
    assert_eq!(site.everything(), before);
}

/// Every mixture of the four columns. The table takes no other one, and the reader neither when the checks are off.
#[test]
fn a_mark_is_that_of_a_rollback_or_of_the_node_file_and_never_a_mixture_of_the_two() {
    let (mut site, _) = altered("");
    let [checked, unchecked] = [1, 2].map(|_| Connection::open(site.folder.file()).unwrap());
    let off = "PRAGMA ignore_check_constraints = ON";
    unchecked.execute_batch(off).unwrap();
    let rollback = |first, last| Some(Some(FilledBy::Rollback { first, last }));
    let numbers = ["NULL", "1", "2"];
    let numbers = numbers.map(|first| numbers.map(|last| [first, last]));
    for code in ["NULL", "'rollback'", "'node_file'"] {
        for [first, last] in numbers.into_iter().flatten() {
            for changes in ["NULL", "3"] {
                let expected = match (code, first, last, changes) {
                    ("NULL", "NULL", "NULL", "NULL") => Some(None),
                    ("'node_file'", "NULL", "NULL", "3") => Some(Some(FilledBy::NodeFile)),
                    ("'rollback'", "1", "1", "3") => rollback(1, 1),
                    ("'rollback'", "1", "2", "3") => rollback(1, 2),
                    ("'rollback'", "2", "2", "3") => rollback(2, 2),
                    _ => None,
                };
                let sets = mark(code, [first, last, changes]);
                let does = format!("UPDATE model_draft SET {sets}");
                let is_taken = checked.execute_batch(&does).is_ok();
                assert_eq!(is_taken, expected.is_some(), "{sets}");
                unchecked.execute_batch(&does).unwrap();
                let found = site.read(id(1)).map(|it| it.filling.map(|mark| mark.by));
                let refused = DraftRefused::Altered("filling");
                assert_eq!(found, expected.ok_or(refused), "{sets}");
            }
        }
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
