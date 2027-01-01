//! What a start publishes of the file on a store, and what it leaves alone.

use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::id::kind;
use kelva_model::draft::DraftRef;
use kelva_model::revision::head_record;
use kelva_model::rows::RowId;
use kelva_node::configuration::rows_of;
use kelva_node::head::{NoHead, read};
use serde_json::{Value, json};

use crate::fixture::{accepted, edit, good, id, set};
use crate::starts::Starts;

fn a_point(number: u16) -> RowId {
    RowId {
        record: "point".to_owned(),
        key: id::<kind::Point>(number).to_string(),
    }
}

/// The good file with the point that has the operating mode called this, and with this zone.
fn file(mode: &str, zone: &str) -> String {
    edit(
        &edit(&good(), "Operating mode", mode),
        "America/Chicago",
        zone,
    )
}

/// The same without one of its points.
fn without_the_note(text: &str) -> String {
    let begin = text.find("[[points]] # note").unwrap();
    edit(text, &text[begin..text.find("[rule]").unwrap()], "")
}

/// A row of a record that no file has, and what it says.
fn a_role() -> (RowId, Value) {
    let row = RowId {
        record: "role".to_owned(),
        key: "night".to_owned(),
    };
    (row, json!({ "rights": ["read"] }))
}

#[tokio::test]
async fn a_first_start_publishes_the_whole_site_as_the_node_file_and_the_same_file_nothing() {
    let first = accepted(&good());
    let mut starts = Starts::new();
    let head = starts.start(&first).await.unwrap().unwrap();
    assert_eq!(head.revision(), 1);
    let rows = rows_of(first.site()).unwrap();
    let store = starts.store.store();
    assert_eq!(read(store).unwrap().rows(), &rows);

    let mut writer = store.writer(&kelva_node::head::TABLES).unwrap();
    let record = writer.read(head_record).unwrap().unwrap();
    assert_eq!(record.publisher.reveal_personal(), "Node file");
    let says = format!(
        "Node file: {} new, 0 changed and 0 removed rows",
        rows.len()
    );
    assert_eq!(record.summary, says);
    assert_eq!(record.published_at, starts.clock.clock().now().civil());
    let build = record.checked_by;
    assert_eq!(build.node_version, env!("CARGO_PKG_VERSION"));
    let pin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ENGINE_PIN");
    let pin = std::fs::read_to_string(pin).unwrap();
    assert_eq!(build.pins["engine"], pin.trim());
    let library = open_control_library::LIBRARY_COMMIT.map(str::to_owned);
    assert_eq!(build.pins.get("library"), library.as_ref());
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let manifest = std::fs::read_to_string(manifest).unwrap();
    let mut entries = manifest.lines();
    let stack = entries.find(|line| line.starts_with("bacnet-client = "));
    let commit = format!("rev = \"{}\"", build.pins["bacnet"]);
    assert!(stack.unwrap().contains(&commit), "{commit}");

    let by = "SELECT kind || ' ' || iif(instr(body, ?1), 'with the digest', '') FROM base_journal";
    let by = by.replace("?1", &format!("'{}'", first.file()));
    let entries = [
        "model.draft.opened ",
        "model.revision.published with the digest",
    ];
    assert_eq!(starts.ask(&by), entries);

    assert_eq!(starts.start(&first).await.unwrap(), None);
    assert_eq!(starts.count(), ["1", "0"]);
    assert_eq!(starts.ask(&by), entries);
}

#[tokio::test]
async fn another_file_is_one_revision_with_its_rows_and_the_old_file_takes_it_back() {
    let old = accepted(&good());
    let mut starts = Starts::after(&old).await;
    let (role, rights) = a_role();
    starts.store.publish_as_a_person(&role, &rights);
    let text = file("Mode", "America/Chicago");
    let new = accepted(&without_the_note(&text));
    for (file, says) in [
        (&new, "Node file: 0 new, 1 changed and 1 removed rows"),
        (&old, "Node file: 1 new, 1 changed and 0 removed rows"),
    ] {
        let was = starts.count()[0].parse::<u64>().unwrap();
        let head = starts.start(file).await.unwrap().unwrap();
        assert_eq!(head.revision(), was + 1);
        let summary = "SELECT summary FROM model_revision ORDER BY number DESC LIMIT 1";
        assert_eq!(starts.ask(summary), [says]);
        // What the file has no table for stays.
        let head = read(starts.store.store()).unwrap();
        assert_eq!(Value::Object(head.rows()[&role].clone()), rights);
        assert_eq!(head.rows().len(), 1 + rows_of(file.site()).unwrap().len());
    }
}

/// The key of the file still has the old one. A start that puts it back would move every schedule of the site.
#[tokio::test]
async fn a_zone_that_a_person_has_published_stays_whatever_the_file_says_and_the_start_says_so() {
    let [chicago, denver, tokyo] = ["America/Chicago", "America/Denver", "Asia/Tokyo"];
    let old = accepted(&good());
    let mut starts = Starts::after(&old).await;
    starts.person_sets(tokyo);
    let ignored = async |starts: &Starts, file| {
        let wanted = starts.wanted(file).await.unwrap();
        assert_eq!(wanted.zone.name().as_str(), tokyo);
        let ignored = wanted.ignored_zone?;
        assert_eq!(ignored.of_the_site.as_str(), tokyo);
        Some(ignored.of_the_file.as_str().to_owned())
    };
    assert_eq!(ignored(&starts, &old).await.unwrap(), chicago);
    assert_eq!(starts.start(&old).await.unwrap(), None);
    assert_eq!(starts.count(), ["2", "0"]);
    // Everything else of the file is published, and the zone is still that of the person after it.
    let other = accepted(&file("Mode", denver));
    assert_eq!(ignored(&starts, &other).await.unwrap(), denver);
    starts.start(&other).await.unwrap().unwrap();
    assert_eq!(starts.zone().unwrap(), tokyo);
    let without = accepted(&set("[site]", "time_zone", ""));
    assert_eq!(ignored(&starts, &without).await, None);
    starts.start(&without).await.unwrap().unwrap();
    assert_eq!(starts.zone().unwrap(), tokyo);
}

/// One of the service, and one of it under another id, which a site gives it when damage took the first. The person has given
/// theirs the same name, and is called like the file.
#[tokio::test]
async fn the_open_drafts_of_the_node_file_go_at_each_start_and_that_of_a_person_stays() {
    let old = accepted(&good());
    let new = accepted(&file("Mode", "America/Chicago"));
    let (role, rights) = a_role();
    for differs in [false, true] {
        let mut starts = Starts::after(&old).await;
        let _ = starts.filled(&new).await;
        let theirs = starts.store.draft_of_a_person(&role, &rights);
        let difference = starts.wanted(&new).await.unwrap().difference;
        let planned = starts.store.plan(&difference);
        assert_ne!(planned.plan.token.draft.id, theirs);
        assert_eq!(starts.count(), ["1", "3"]);
        let cleared = starts.clear(&old).unwrap().discarded();
        assert_eq!((cleared.discarded, cleared.altered), (2, 0));
        let _ = starts.filled(&new).await;
        let file = if differs { &new } else { &old };
        assert_eq!(starts.start(file).await.unwrap().is_some(), differs);
        let open = starts.ask("SELECT id FROM model_draft WHERE state = 'open'");
        assert_eq!(open, [theirs.to_string()]);
    }
}

/// Whoever has the store open beside a node that starts. The draft is whole then, and nobody has published it yet. It has one
/// row that is new and one that is another.
#[tokio::test]
async fn what_somebody_else_changes_before_the_draft_is_published_is_not_published_as_the_files() {
    let old = accepted(&without_the_note(&good()));
    let new = accepted(&file("Mode", "America/Chicago"));
    type Interferes = fn(&mut Starts);
    let cases: [(&str, u32, Interferes); 7] = [
        ("a change more", 1, |starts| {
            let open = "SELECT id FROM model_draft WHERE state = 'open'";
            let id = starts.ask(open)[0].parse().unwrap();
            let (at, (role, rights)) = (DraftRef { id, revision: 2 }, a_role());
            starts.store.add_as_a_person(at, Some(1), &role, &rights);
        }),
        ("another step of the draft", 1, |starts| {
            starts.by_hand("UPDATE model_draft SET revision = 3 WHERE state = 'open'");
        }),
        ("another value in the same change", 1, |starts| {
            starts
                .by_hand("UPDATE model_draft_change SET after = replace(after, 'Mode', 'Fashion')");
        }),
        ("a change more, and no step", 1, |starts| {
            starts.by_hand(
                "INSERT INTO model_draft_change SELECT draft, 3, at_utc_us, actor, source, reason, 'role', 'night',
                     read_in, NULL, '{\"rights\":[\"read\"]}', NULL, NULL FROM model_draft_change
                 WHERE ordinal = 1 AND draft IN (SELECT id FROM model_draft WHERE state = 'open')",
            );
        }),
        ("the same for another row", 1, |starts| {
            let another = a_point(99).key;
            starts.by_hand(&format!(
                "UPDATE model_draft_change SET key = '{another}' WHERE before IS NULL AND after LIKE '%Nöte%'
                     AND draft IN (SELECT id FROM model_draft WHERE state = 'open')"
            ));
        }),
        ("another head", 2, |starts| {
            let (role, rights) = a_role();
            starts.store.publish_as_a_person(&role, &rights);
        }),
        ("another head with another value of the row", 2, |starts| {
            let (row, head) = (a_point(5), read(starts.store.store()).unwrap());
            let mut point = Value::Object(head.rows()[&row].clone());
            point["name"] = json!("Fashion");
            starts.store.publish_as_a_person(&row, &point);
        }),
    ];
    for (case, revisions, interferes) in cases {
        let mut starts = Starts::after(&old).await;
        let filled = starts.filled(&new).await;
        interferes(&mut starts);
        let refused = filled.publish().unwrap_err();
        assert!(
            matches!(refused, NoHead::NotAsWorkedOut),
            "{case}: {refused}"
        );
        let count = |revisions: u32, open: &str| [revisions.to_string(), open.to_owned()];
        assert_eq!(starts.count(), count(revisions, "1"), "{case}");
        starts.start(&new).await.unwrap().unwrap();
        assert_eq!(starts.count(), count(revisions + 1, "0"), "{case}");
    }
}

/// The clock of a box without a battery stands anywhere until the network has set it.
#[tokio::test]
async fn a_start_publishes_its_file_also_when_the_clock_has_gone_back_a_year_or_to_before_1970() {
    let mut starts = Starts::after(&accepted(&good())).await;
    let year = Duration::from_secs(365 * 86_400);
    let now = starts.clock.clock().now().civil();
    for (mode, at) in [
        ("One", now - year),
        ("Two", UNIX_EPOCH - year),
        ("Three", now),
    ] {
        starts.clock.set_civil(at);
        let file = accepted(&file(mode, "America/Chicago"));
        starts.start(&file).await.unwrap().unwrap();
        assert_eq!(starts.start(&file).await.unwrap(), None);
    }
    assert_eq!(starts.count(), ["4", "0"]);
}

/// The debug form of a step is what gets into the log by mistake, and the path of the store tells who the user is.
#[tokio::test]
async fn the_debug_form_of_a_step_shows_the_file_by_its_digest_and_not_where_the_store_is() {
    let starts = Starts::after(&accepted(&good())).await;
    let new = accepted(&file("Mode", "America/Chicago"));
    let folder = starts.file();
    let folder = folder.parent().unwrap().to_str().unwrap();
    let cleared = format!("{:?}", starts.clear(&new).unwrap());
    let filled = format!("{:?}", starts.filled(&new).await);
    for (shown, more) in [(cleared, "discarded: 0"), (filled, "changes: 1")] {
        assert!(
            !shown.contains(folder) && !shown.contains("Mode"),
            "{shown}"
        );
        let digest = new.file().to_string();
        assert!(shown.contains(&digest) && shown.contains(more), "{shown}");
    }
}
