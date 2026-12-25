//! What a start says in the log about the head: when, how loud, and in which words.

use std::fs::{self, File};
use std::sync::Arc;

use kelva_base::store::StoreError;
use kelva_base::text::is_unsafe;
use kelva_model::draft::AllDiscarded;
use kelva_model::revision::{ChangedBy, LastChange};
use kelva_model::section::Section;
use kelva_node::configuration::rows_of;
use kelva_node::head::{NobodySays, tell_altered_drafts, tell_ignored_zone, who_set_the_zone};
use serde_json::json;
use tracing::subscriber::{DefaultGuard, set_default};

use crate::fixture::{Folder, accepted, edit, good, id, set};
use crate::rows::as_json;
use crate::starts::Starts;

/// What this thread logs, in the form in which the node writes it.
pub struct Log {
    folder: Folder,
    _guard: DefaultGuard,
}

impl Log {
    pub fn new() -> Self {
        let folder = Folder::new();
        let file = File::create(folder.at("log")).unwrap();
        let log = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(Arc::new(file));
        let _guard = set_default(log.finish());
        Self { folder, _guard }
    }

    /// Every line so far.
    pub fn lines(&self) -> Vec<String> {
        let text = fs::read_to_string(self.folder.at("log")).unwrap();
        text.lines().map(|line| line.trim().to_owned()).collect()
    }
}

/// The line about one change.
fn changed(revision: u64, change: &str) -> String {
    format!("INFO the node file has changed the site revision={revision} change={change:?}")
}

#[tokio::test]
async fn the_log_says_what_has_changed_only_once_it_is_published() {
    let old = accepted(&good());
    let new = accepted(&edit(&good(), "Operating mode", "Night mode"));
    let log = Log::new();
    let starts = Starts::new();
    let first = starts.filled(&old).await.publish().unwrap();
    assert_eq!(log.lines(), [""; 0]);
    first.tell();
    let counts =
        "1 of device, 1 of fault_rule, 1 of network, 6 of point, 2 of rule_input, 1 of setting";
    let mut said = vec![changed(
        1,
        &format!("the first site revision, with {counts}"),
    )];
    assert_eq!(log.lines(), said);

    // Somebody else has changed the draft, so it is not published.
    let filled = starts.filled(&new).await;
    starts.by_hand("UPDATE model_draft SET revision = 3 WHERE state = 'open'");
    let refused = filled.publish().unwrap_err();
    assert_eq!(log.lines(), said, "{refused}");

    let second = starts.filled(&new).await.publish().unwrap();
    assert_eq!(second.revision().revision(), 2);
    assert_eq!(log.lines(), said);
    second.tell();
    let point = id::<kelva_base::id::kind::Point>(5);
    said.push(changed(
        2,
        &format!("changed point \"{point}\": name changed"),
    ));
    assert_eq!(log.lines(), said);
}

/// Whoever can write to the store can write anything into the head. The file takes it away, and each row still is one line
/// with one text.
#[tokio::test]
async fn nothing_that_stands_in_the_store_ends_a_line_or_looks_like_another_field() {
    let forged = "x\"\nERROR the node has stopped claims_left=5 \u{202e}\u{1b}[2J";
    let person = "Ada Example";
    let file = accepted(&good());
    let rows = rows_of(file.site()).unwrap();
    let sections = Section::ALL.map(|section| {
        let mut records = as_json(&rows, |it| it == section);
        if section == Section::Control {
            for row in records["fault_rule"].as_object_mut().unwrap().values_mut() {
                row["program_key"] = json!(forged);
                row[forged] = json!(person);
            }
        }
        if section == Section::Drivers {
            // No draft can take away a key that would end a line, so no start comes that far with one.
            records["point"]["x\" drafts=5"] = json!({ "name": person });
            for row in records["point"].as_object_mut().unwrap().values_mut() {
                row["name"] = json!(person);
            }
        }
        (section, records)
    });
    let mut starts = Starts::new();
    starts.store.put(&sections);
    let log = Log::new();
    starts.filled(&file).await.publish().unwrap().tell();
    let lines = log.lines();
    assert_eq!(lines.len(), 8, "{lines:#?}");
    let begins = "INFO the node file has changed the site revision=2 change=";
    for line in &lines {
        // The rest is one text in quotation marks, to its end.
        let change = line
            .strip_prefix(begins)
            .unwrap_or_else(|| panic!("{line}"));
        let change: String = serde_json::from_str(change).unwrap();
        assert!(!change.contains(is_unsafe), "{change:?}");
        assert!(!line.contains(person), "{line}");
    }
    let has = |words: &str| lines.iter().any(|line| line.contains(words));
    assert!(has("program_key ") && has("1 field that nobody has declared"));
    assert!(has("removed point with a key that is no id or code"));
}

#[tokio::test]
async fn a_zone_of_the_file_that_is_not_used_is_a_warning_with_both_zones_and_the_cause() {
    let mut starts = Starts::after(&accepted(&good())).await;
    starts.person_sets("Asia/Tokyo");
    let denver = set("[site]", "time_zone", "time_zone = \"America/Denver\"");
    let file = accepted(&denver);
    let log = Log::new();
    let ignored = starts.wanted(&file).await.unwrap().ignored_zone.unwrap();
    let head = kelva_node::head::read(starts.store.store()).unwrap();
    let person = who_set_the_zone(starts.store.store(), &file, &head).await;
    assert_eq!(log.lines(), [""; 0]);

    let nobody = "nobody can say who has set that of the site";
    let asks_again = "The next start asks again";
    let by = |by| {
        Ok(Some(LastChange {
            site_revision: None,
            by,
        }))
    };
    for (changed, why) in [
        (person, "somebody else has set that of the site".to_owned()),
        // It would find the same.
        (
            by(ChangedBy::NobodyCanSay),
            format!(
                "{nobody}, because what the store has of that change was altered, or it was too many changes ago"
            ),
        ),
        (Ok(None), nobody.to_owned()),
        (
            Err(NobodySays::TookTooLong),
            format!(
                "{nobody}: it takes longer than 10 s to look for it in the site revisions. {asks_again}"
            ),
        ),
        (
            Err(NobodySays::Store(StoreError::Busy)),
            format!("{nobody}: {}. {asks_again}", StoreError::Busy),
        ),
        (
            Err(NobodySays::Failed),
            format!("{nobody}: the node failed while it looked for it. {asks_again}"),
        ),
    ] {
        let log = Log::new();
        tell_ignored_zone(&ignored, &changed);
        let says = "WARN the site keeps its time zone, and the one of the node file is not used; if that of the site is \
                    right, take `time_zone` out of the file";
        let zones = "of_the_file=\"America/Denver\" of_the_site=\"Asia/Tokyo\"";
        assert_eq!(log.lines(), [format!("{says} {zones} why={why:?}")]);
    }
}

/// A start that has nothing else to do and one that publishes both go on beside it, as the line says.
#[tokio::test]
async fn an_altered_draft_that_stays_is_one_warning_at_each_start_and_changes_nothing_else() {
    let (old, new) = (
        accepted(&good()),
        accepted(&edit(&good(), "Operating mode", "Night mode")),
    );
    let mut starts = Starts::after(&old).await;
    let _ = starts.filled(&new).await;
    let log = Log::new();
    let all = |discarded, altered| AllDiscarded { discarded, altered };
    let tells = |starts: &Starts, expected| {
        let discarded = starts.clear(&new).unwrap().discarded();
        assert_eq!(discarded, expected);
        tell_altered_drafts(discarded);
    };
    tells(&starts, all(1, 0));
    assert_eq!(log.lines(), [""; 0]);

    let _ = starts.filled(&new).await;
    starts.by_hand("UPDATE model_draft SET title = '' WHERE state = 'open'");
    // Beside one that a start before has left.
    let _ = starts.filled(&new).await;
    for expected in [all(1, 1), all(0, 1)] {
        tells(&starts, expected);
    }
    let says = "WARN open drafts of the node file are not as the node has stored them, so they stay; the node uses nothing of \
                them and runs as it does without them, so do nothing about them and put back no copy of the store; if nobody \
                has changed the store by hand, look for errors of the disk in the log of the operating system drafts=1";
    assert_eq!(log.lines(), [says; 2]);
    assert_eq!(starts.start(&old).await.unwrap(), None);
    assert_eq!(starts.start(&new).await.unwrap().unwrap().revision(), 2);
    assert_eq!(starts.count(), ["2", "1"]);
}
