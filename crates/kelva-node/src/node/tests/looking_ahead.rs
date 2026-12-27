//! What the check of a node file says of the next start, held against that start.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use kelva_base::store::{InTheWay, Look, ReadTables, Shape, StoreError};
use kelva_model::revision::Unreadable;
use kelva_model::section::Section;
use rusqlite::Transaction;
use serde_json::json;

use super::building::{Building, Folder, Log, SECOND, mode, tables};
use super::counting::{after, files, refused};
use super::publishing::{HAS_CHANGED, beside_a_hanging_thread, count, leave_no_site_revision};
use super::site_store::SiteStore;
use crate::configuration::time_zone_row;
use crate::head::NoHead;
use crate::look_ahead::{Outlook, Takes, is_for, is_open_to_its_owner, of, takes, what_it_means};
use crate::node::StartFailed;

impl Building {
    /// What the check says now. It changes nothing: SQLite may make an empty log and the index of one, and that is all.
    async fn outlook(&self) -> Outlook {
        let stored = || {
            let mut files = files(self);
            files.retain(|name, bytes| {
                !name.ends_with("-shm") && !(name.ends_with("-wal") && bytes.is_empty())
            });
            files
        };
        let before = stored();
        let outlook = of(&self.configuration()).await;
        assert!(stored() == before, "the files changed");
        outlook
    }

    async fn takes(&self) -> Takes {
        match self.outlook().await {
            Outlook::Takes(takes) => takes,
            other => panic!("{other}"),
        }
    }

    /// Starts a node with the file of now and stops it. Gives the lines of its log about what it has changed, and holds that
    /// the check has said just these before.
    async fn starts_as_foretold(&self) -> Vec<String> {
        let takes = self.takes().await;
        let log = Log::new();
        let node = self.start("first").await;
        assert!(node.node.stop().await.is_in_order());
        let revision = count(self, "model_revision");
        let foretold = takes
            .changes()
            .iter()
            .map(|change| format!("INFO {HAS_CHANGED} revision={revision} change={change:?}"));
        assert_eq!(log.with(HAS_CHANGED), foretold.collect::<Vec<_>>());
        let zone = format!("the site has its time zone zone={} ", takes.zone().name());
        assert_eq!(log.with(&zone).len(), 1, "{zone}");
        takes.changes().to_vec()
    }
}

/// Lines that hold what a person has written would end up in a log.
#[tokio::test(start_paused = true)]
async fn a_start_changes_what_the_check_has_said_and_nothing_else() {
    let mut building = Building::with_modes(1).await;
    building.modes = 0;
    let first = building.starts_as_foretold().await;
    let counts = "the first site revision, with 1 of device, 1 of fault_rule, 1 of network, 3 of point, 2 of rule_input";
    assert_eq!(first, [counts]);
    assert_eq!(building.starts_as_foretold().await, [""; 0]);

    building.modes = 1;
    let status = "input = \"Fan_On_Off_Status__Supply_Fan\"";
    let passes =
        format!("{status}\ndevice_fault = \"pass\"\ndevice_fault_reason = \"Ada Example says so\"");
    building.says(&[
        ("Supply fan status", "Proof for Ada Example"),
        ("range = [10, 30]", "range = [10, 31]"),
        ("port = 47808", "port = 47809"),
        (status, &passes),
    ]);
    let lines = building.starts_as_foretold().await;
    assert_eq!(lines.len(), 4, "{lines:?}");
    // The strongest class first.
    assert!(lines[0].starts_with("changed rule_input"), "{lines:?}");
    let says = |words: &str| lines.iter().any(|line| line.contains(words));
    assert!(
        says("device_fault_reason") && says("name changed"),
        "{lines:?}"
    );
    assert!(says(&format!("new point \"{}\"", mode(1))), "{lines:?}");
    assert!(!says("Ada") && !says("Supply fan"), "{lines:?}");

    building.is_in("America/Chicago");
    let lines = building.starts_as_foretold().await;
    assert_eq!(lines.len(), 4, "{lines:?}");
    // The file does not name the zone any more, and the site keeps it.
    building.says(&[("[network]", "# As it was.\n[network]")]);
    assert_eq!(building.starts_as_foretold().await, [""; 0]);
    let takes = building.takes().await;
    assert_eq!(takes.zone().name().as_str(), "America/Chicago");
}

/// The build before has left no site revisions.
#[tokio::test(start_paused = true)]
async fn the_check_makes_no_table_that_the_store_does_not_have() {
    let (building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    leave_no_site_revision(&building);
    let before = tables(&building.store());
    let says = building.takes().await.to_string();
    let store = building.store();
    let begins =
        format!("The store {store:?} has no site yet. The first start publishes it:\n  the first");
    assert!(says.starts_with(&begins), "{says}");
    assert_eq!(tables(&store), before);
    assert_eq!(building.starts_as_foretold().await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_check_refuses_what_the_start_refuses_and_in_its_words() {
    let another = Building::new().await;
    let other = rusqlite::Connection::open(another.store()).unwrap();
    other.execute_batch("CREATE TABLE recipe (x)").unwrap();
    drop(other);
    let letter = Building::new().await;
    fs::write(letter.store(), "a letter that somebody wrote ".repeat(100)).unwrap();
    let altered = after("UPDATE model_section_document SET document = document || ' '").await;
    let lost = after("").await;
    lost.break_table("model_section_document");
    let with_row = async |section, row| {
        let building = after("").await;
        SiteStore::at(&building.store()).put(&[(section, row)]);
        building
    };
    let nowhere = json!({ "setting": { "site.time_zone": { "value": "America/Nowhere" } } });
    let cases = [
        ("another program", another),
        ("no database", letter),
        (
            "a table of the build before",
            after("CREATE TABLE faults_event (x)").await,
        ),
        (
            "another shape",
            after("ALTER TABLE points_claim ADD COLUMN more TEXT").await,
        ),
        ("an altered section", altered),
        ("a lost page", lost),
        (
            "an unknown record",
            with_row(Section::Model, json!({ "pump": { "P1": {} } })).await,
        ),
        (
            "a zone that nobody knows",
            with_row(Section::Settings, nowhere).await,
        ),
    ];
    for (what, building) in cases {
        let outlook = building.outlook().await;
        assert!(matches!(outlook, Outlook::Refused(_)), "{what}: {outlook}");
        let not_started = building.try_start("first").await.err().unwrap();
        assert_eq!(outlook.to_string(), not_started.to_string(), "{what}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_zone_of_the_file_that_the_site_does_not_take_is_said_with_the_reason() {
    let mut building = after("").await;
    let row = json!({ "value": "Asia/Tokyo" });
    SiteStore::at(&building.store()).publish_as_a_person(&time_zone_row(), &row);
    building.is_in("America/Chicago");
    let says = building.takes().await.to_string();
    let expected = "A start would change nothing of the site. Its revision 2 says the same.\n\
                    Not of the file: the site keeps its time zone, and the one of the node file is not used; if that of the \
                    site is right, take `time_zone` out of the file. The file names \"America/Chicago\" and the site has \
                    \"Asia/Tokyo\": somebody else has set that of the site.\n\
                    Only the site was read and compared. ";
    assert!(says.starts_with(expected), "{says}");
    assert_eq!(building.starts_as_foretold().await, [""; 0]);
}

/// The issue asks for it: whoever reads the first hundred lines has to see what is commanded in another way.
#[tokio::test(start_paused = true)]
async fn of_many_changes_the_strongest_is_told_and_the_rest_is_counted() {
    let mut building = Building::with_modes(105).await;
    building.starts_as_foretold().await;
    let names = (1..=105).map(|number| {
        let name = |word| format!("name = \"{word} {number}\"\n");
        (name("Operating mode"), name("Mode"))
    });
    let mut edits: Vec<_> = names.collect();
    let status = "input = \"Fan_On_Off_Status__Supply_Fan\"";
    let passes = format!("{status}\nout_of_service = \"hold\"");
    edits.push((status.to_owned(), passes));
    building.edits = edits;
    let lines = building.starts_as_foretold().await;
    assert_eq!(lines.len(), 101);
    assert!(lines[0].starts_with("changed rule_input"), "{}", lines[0]);
    assert!(lines[100].contains("6 of point"), "{}", lines[100]);
}

/// A check that says "refused" of a store that is only busy would keep a person from a restart that is right.
#[test]
fn only_what_a_look_has_found_in_the_store_refuses_a_start_and_not_that_a_look_has_failed() {
    let other = || StoreError::Sqlite("words".to_owned());
    for (error, in_the_way, is_refused) in [
        (StoreError::OtherProgram, None, true),
        (StoreError::OtherShape("points_claim"), None, true),
        (other(), Some(InTheWay::Damage), true),
        (other(), None, false),
        (StoreError::Busy, None, false),
        (StoreError::Full, None, false),
        (StoreError::ReadOnly, None, false),
        (StoreError::Gone, None, false),
        (StoreError::Setting("temp_store"), None, false),
    ] {
        let of_the_head = NoHead::NotRead(Unreadable::Store(error.clone()).into());
        for why in [
            StartFailed::Store(error.clone()),
            StartFailed::Head(Box::new(of_the_head)),
        ] {
            let refused = why.to_string();
            let outlook = what_it_means(Path::new("/node.db"), Err(why), in_the_way);
            let expected = if is_refused {
                assert!(matches!(outlook, Outlook::Refused(_)), "{outlook:?}");
                refused
            } else {
                assert!(matches!(outlook, Outlook::NotKnown(_)), "{outlook:?}");
                format!(
                    "This check has not looked into the store \"/node.db\": {error}. So it does not say what a start would \
                     change, and what is in the store can still refuse one. Put that right, and check again before you \
                     restart the node."
                )
            };
            assert_eq!(outlook.to_string(), expected);
        }
    }
}

/// The start would not refuse it, and that is why nobody may take the answer for a yes. The first reading has found it, and the
/// file can be back by the second.
#[tokio::test(start_paused = true)]
async fn a_log_that_lies_alone_is_told_whatever_else_was_found_and_no_start_is_advised() {
    let (building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    let store = building.store();
    for (is_there, begins) in [(true, " is empty, but"), (false, " is not there, but")] {
        let alone = Some(InTheWay::LogAlone {
            bytes: 4152,
            is_there,
        });
        let file = building.configuration();
        for taken in [
            takes(&Look::at(&store), true, &file).await,
            Err(StartFailed::Store(StoreError::Gone)),
        ] {
            let outlook = what_it_means(&store, taken, alone);
            assert!(matches!(outlook, Outlook::NotKnown(_)), "{outlook:?}");
            let expected = format!(
                "The store {store:?}{begins} the log beside it has 4152 bytes: what was stored last, or all of it. Do not \
                 start the node. It would begin with an empty store, and what the log has would be lost. Copy the whole \
                 folder of the store before you do anything else. Never put an older copy of the store beside this log: the two \
                 would be mixed, and nothing would tell."
            );
            assert_eq!(outlook.to_string(), expected);
        }
    }
}

/// The start reads more than the site. It is refused here because its counter is used up, or because the end of the journal is
/// damaged.
#[tokio::test(start_paused = true)]
async fn what_is_wrong_outside_of_the_site_is_not_seen_and_the_check_says_so() {
    let used_up = format!("UPDATE base_start SET start = {}", i64::MAX);
    let damaged = "PRAGMA ignore_check_constraints = ON; UPDATE base_journal SET hash = x'00' \
                   WHERE sequence = (SELECT max(sequence) FROM base_journal)";
    for does in [&*used_up, damaged] {
        let building = after(does).await;
        let why = refused(&building).await;
        assert!(matches!(why, StartFailed::NotCounted(_)), "{why:?}");
        let says = building.takes().await.to_string();
        let but = "If something else in the store is damaged, a start can still be refused.";
        assert!(
            says.starts_with("A start would change nothing of the site."),
            "{says}"
        );
        assert!(says.ends_with(but), "{says}");
    }
}

/// Another program has had the store without a write-ahead log, and was killed in the middle of a change. The file has a part of
/// it.
#[tokio::test(start_paused = true)]
async fn the_change_of_a_killed_program_is_left_to_the_start_which_takes_it_back() {
    let building = after("PRAGMA journal_mode = DELETE").await;
    let store = building.store();
    let other = rusqlite::Connection::open(&store).unwrap();
    let begins = "PRAGMA foreign_keys = OFF; PRAGMA cache_size = 2; BEGIN IMMEDIATE; DELETE FROM base_journal;
                  CREATE TABLE theirs (x TEXT);
                  WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 200)
                  INSERT INTO theirs SELECT hex(zeroblob(500)) FROM n;";
    other.execute_batch(begins).unwrap();
    let left = files(&building);
    drop(other);
    for (name, bytes) in &left {
        fs::write(store.with_file_name(name), bytes).unwrap();
    }
    assert!(left["node.db-journal"].len() > 512);
    let Outlook::NotKnown(why) = building.outlook().await else {
        panic!("it was looked into");
    };
    let expected = format!(
        "This check has not looked into the store {store:?}: a program was killed in the middle of a change to it, and the \
         journal of that change is still beside it. The next start takes the change back first. So this check does not say what \
         a start would change, and what is in the store can still refuse one. Leave the journal where it is: without it the \
         store is damaged."
    );
    assert_eq!(why, expected);
    let node = building.start("first").await;
    assert_eq!(count(&building, "model_revision"), "1");
    assert_eq!(count(&building, "base_start"), "2");
    assert!(!tables(&store).contains(&"theirs".to_owned()));
    assert!(node.node.stop().await.is_in_order());
}

/// A start makes the store at the end of the link, and no folder for it.
#[tokio::test(start_paused = true)]
async fn a_link_to_where_no_store_is_yet_is_told_as_the_start_takes_it() {
    let (building, elsewhere) = (Building::new().await, Folder::new());
    let folder = elsewhere.store().with_file_name("of the store");
    let (store, place) = (building.store(), folder.join("node.db"));
    symlink(&place, &store).unwrap();
    let Outlook::NotKnown(why) = of(&building.configuration()).await else {
        panic!("there is no folder");
    };
    let begins = format!(
        "There is no store {store:?} yet, and no folder for it: it is a link to {place:?}. A start does not make the folder and \
         is refused without it. If that is on a disk that is missing now, the store can be there, so bring the disk back first. "
    );
    assert!(why.starts_with(&begins), "{why}");
    let why = building.try_start("first").await.err().unwrap().why;
    assert!(matches!(why, StartFailed::Store(_)), "{why:?}");

    fs::create_dir(&folder).unwrap();
    let Outlook::Takes(takes) = of(&building.configuration()).await else {
        panic!("the folder is there");
    };
    let begins = format!("There is no store {store:?} yet. The first start makes it ");
    assert!(takes.to_string().starts_with(&begins), "{takes}");
    let node = building.start("first").await;
    assert!(node.node.stop().await.is_in_order());
    assert!(place.is_file());
}

#[test]
fn only_the_user_whose_store_it_is_and_root_may_look() {
    for (owner, user, may) in [
        (1000, 1000, true),
        (1000, 0, true),
        (0, 0, true),
        (1000, 1001, false),
        (0, 1000, false),
    ] {
        assert_eq!(is_for(owner, user).is_ok(), may, "{owner} {user}");
    }
    let says = is_for(1000, 1001).unwrap_err();
    assert!(
        says.starts_with("it belongs to user 1000, and this is user 1001, "),
        "{says}"
    );
    assert!(
        says.ends_with("; run the check as user 1000 or as root"),
        "{says}"
    );
}

/// SQLite gives the mode of the store to what it makes beside it, and that would refuse the start after the store itself was
/// put right.
#[tokio::test(start_paused = true)]
async fn a_store_that_its_owner_may_not_write_to_is_not_looked_into_and_starts_when_that_is_changed()
 {
    let building = after("").await;
    let store = building.store();
    let before = files(&building);
    fs::set_permissions(&store, fs::Permissions::from_mode(0o444)).unwrap();
    let Outlook::NotKnown(why) = building.outlook().await else {
        panic!("it was looked into");
    };
    let begins = format!(
        "This check has not looked into the store {store:?}: its owner may not write to it. The node cannot do that either, \
         and a start is refused until that is changed. So it does not say what a start would change, "
    );
    assert!(why.starts_with(&begins), "{why}");
    assert!(files(&building) == before, "the check has left something");
    fs::set_permissions(&store, fs::Permissions::from_mode(0o644)).unwrap();
    let node = building.start("first").await;
    assert!(node.node.stop().await.is_in_order());
}

/// Root gets this answer for each of them. The rights of a group and of everybody else are no matter.
#[test]
fn a_store_is_for_its_owner_to_read_and_to_write() {
    for (mode, may_not) in [
        (0o100_600, None),
        (0o100_644, None),
        (0o100_466, Some("write to it")),
        (0o100_266, Some("read it")),
        (0o100_066, Some("read it")),
    ] {
        let says = is_open_to_its_owner(mode).err();
        let expected = may_not.map(|what| format!("its owner may not {what}. "));
        assert_eq!(says.is_some(), expected.is_some(), "{mode:o}");
        let (says, expected) = (says.unwrap_or_default(), expected.unwrap_or_default());
        assert!(says.starts_with(&expected), "{mode:o}: {says}");
    }
}

/// Another program that keeps the file to itself, as one does that copies it.
#[tokio::test(start_paused = true)]
async fn a_store_that_does_not_answer_is_not_looked_into_and_refuses_nothing() {
    let building = after("").await;
    let other = rusqlite::Connection::open(building.store()).unwrap();
    let keeps = "PRAGMA locking_mode = EXCLUSIVE; BEGIN IMMEDIATE; CREATE TABLE theirs (x); COMMIT";
    other.execute_batch(keeps).unwrap();
    let outlook = of(&building.configuration()).await;
    let Outlook::NotKnown(why) = outlook else {
        panic!("{outlook}");
    };
    let store = building.store();
    let begins = format!(
        "This check has not looked into the store {store:?}: another connection keeps the node store busy. So it does not say"
    );
    assert!(why.starts_with(&begins), "{why}");
}

/// A store whose second reading, that of who has set the zone, does not come back before this ends.
#[derive(Clone)]
struct Hangs {
    store: Look,
    readings: Arc<AtomicUsize>,
    until: Arc<Mutex<Receiver<()>>>,
}

impl ReadTables for Hangs {
    fn read_tables<T, E: From<StoreError>>(
        &self,
        shapes: &[Shape],
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        if self.readings.fetch_add(1, Ordering::SeqCst) == 1 {
            let _ = self.until.lock().unwrap().recv();
        }
        self.store.read_tables(shapes, read)
    }
}

/// The next start asks again and can have the answer. So nobody knows whether it is refused.
#[tokio::test(start_paused = true)]
async fn without_an_answer_to_who_has_set_the_zone_nothing_is_said_for_sure() {
    let mut building = Building::new().await;
    building.is_in("America/Chicago");
    building.starts_as_foretold().await;
    building.is_in("America/Denver");
    let nowhere = json!({ "setting": { "site.time_zone": { "value": "America/Nowhere" } } });
    for is_wrong in [false, true] {
        if is_wrong {
            SiteStore::at(&building.store()).put(&[(Section::Settings, nowhere.clone())]);
        }
        let (_lets_go, until) = channel();
        let store = Hangs {
            store: Look::at(&building.store()),
            readings: Arc::default(),
            until: Arc::new(Mutex::new(until)),
        };
        let file = building.configuration();
        let takes = beside_a_hanging_thread(SECOND, takes(&store, true, &file)).await;
        let outlook = what_it_means(&building.store(), takes, None);
        let says = outlook.to_string();
        if is_wrong {
            assert!(matches!(outlook, Outlook::NotKnown(_)), "{says}");
            // Whoever starts the node instead can have a site without one.
            let advice = "Nobody can say now whether a start is refused. Check again before you restart the node. ";
            assert!(says.starts_with(advice), "{says}");
        } else {
            assert!(matches!(outlook, Outlook::Takes(_)), "{says}");
            assert!(says.contains("The next start asks again."), "{says}");
        }
    }
}
