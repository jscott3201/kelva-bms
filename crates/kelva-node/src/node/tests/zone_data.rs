//! Which zone data a start uses for the site's time zone, and what it says of it in the journal and in the log.

use std::fs;

use kelva_base::journal::NotAppended;
use kelva_base::store::{ChangeError, Store};
use kelva_base::time_zone::{ZoneName, choose};
use serde_json::{Value as Json, json};
use tokio::sync::watch;

use super::building::{Building, Folder, Log, boot, untrusted};
use super::counting::ask;
use super::made_up_zones::{EARLIER, LATER, MadeUpZones, none};
use super::site_store::SiteStore;
use crate::configuration::time_zone_row;
use crate::node::journal::{Cause, Journal, Stopped};
use crate::node::zone_data::tell;
use crate::node::{NotCounted, StartFailed};

const CHICAGO: &str = "America/Chicago";

/// A release that is later than [`LATER`].
const LATEST: &str = "9999b";

/// The line in the log of each start.
pub const LINE: &str = "the site has its time zone";

const KIND: &str = "node.zone_data.changed";

impl Building {
    /// The file of the node says from now on that the site is in this zone.
    pub fn is_in(&mut self, zone: &str) {
        let site = format!("[site]\ntime_zone = \"{zone}\"\n\n[network]");
        self.edits = vec![("[network]".to_owned(), site)];
    }

    /// Its operating system has this copy from now on, with a file for Chicago.
    fn gets_zones(&mut self, release: &str) -> MadeUpZones {
        let copy = MadeUpZones::at(self.folder.0.join("zones"), release, &[CHICAGO]);
        self.zones = copy.zones();
        copy
    }

    /// Starts a node and stops it. Gives the entries of the zone data that it has written, and the lines in its log of the
    /// time zone.
    async fn start_and_stop(&self) -> (Vec<Json>, Vec<String>) {
        let before = self.last_entry();
        let log = Log::new();
        let node = self.start("first").await;
        assert!(node.node.stop().await.is_in_order());
        (self.entries_after(&before, KIND), log.with(LINE))
    }

    /// Its node was started a hundred times more, and none of the entries of that is about the zone data or the authority of
    /// the node file.
    pub fn journals_a_hundred_starts_and_a_thousand_entries(&self) {
        let store = Store::open(&self.store()).unwrap();
        for _ in 0..100 {
            let clock = self.clock.clock();
            let started = Journal::start(&store, clock, untrusted(), boot("first"), None);
            let (_, mut journal) = started.unwrap();
            for _ in 0..10 {
                let stopped = Stopped::of(Cause::Asked, &[], None);
                journal
                    .write(journal.stamps().now(), false, stopped)
                    .unwrap();
            }
        }
    }

    /// The number of the last entry in the journal, and 0 when there is none.
    pub fn last_entry(&self) -> String {
        let last = "SELECT CAST(ifnull(max(sequence), 0) AS TEXT) FROM base_journal";
        match self.store().exists() {
            true => ask(self, last).concat(),
            false => "0".to_owned(),
        }
    }

    /// The bodies of the entries of this kind with a higher number than this. It reads no other entry, because one before may
    /// be damaged.
    pub fn entries_after(&self, sequence: &str, kind: &str) -> Vec<Json> {
        let bodies = ask(
            self,
            &format!(
                "SELECT body FROM base_journal WHERE kind = '{kind}' AND sequence > {sequence} ORDER BY sequence"
            ),
        );
        bodies
            .iter()
            .map(|body| serde_json::from_str(body).unwrap())
            .collect()
    }

    /// Makes the page with the one entry whose body begins with these words one that nobody can read, as a disk does that
    /// fails.
    pub fn lose_the_page_of(&self, words: &[u8]) {
        const PAGE: usize = 4096;
        /// What a page with rows of a table begins with. The root of the table has an old copy of the entry in its free space.
        const HAS_ROWS: u8 = 0x0D;
        self.damage("PRAGMA wal_checkpoint(TRUNCATE)");
        let mut file = fs::read(self.store()).unwrap();
        let has_the_entry = |page: &&mut [u8]| {
            page[0] == HAS_ROWS && page.windows(words.len()).any(|it| it == words)
        };
        let pages: Vec<_> = file.chunks_mut(PAGE).filter(has_the_entry).collect();
        let [page] = <[_; 1]>::try_from(pages).unwrap();
        page.fill(0xFF);
        fs::write(self.store(), file).unwrap();
    }
}

/// The release of the bundled copy.
fn bundled() -> String {
    let zone = choose(&ZoneName::utc(), &none()).unwrap();
    zone.data().release().to_string()
}

/// The body of an entry, for data that takes the place of `before`.
fn entry(zone: &str, [source, release, reason]: [&str; 3], before: Option<[&str; 2]>) -> Json {
    let before = before.map(|[source, release]| json!({"source": source, "release": release}));
    json!({
        "zone": zone, "source": source, "release": release, "reason": reason, "before": before,
        "previous_unreadable": false,
    })
}

/// The operating system has newer rules for the zone of the site, and none for that of the file.
#[tokio::test(start_paused = true)]
async fn a_zone_that_a_person_has_set_stays_and_the_node_goes_by_its_zone_data() {
    let mut building = Building::new().await;
    building.is_in("Asia/Tokyo");
    building.start_and_stop().await;
    let row = json!({ "value": CHICAGO });
    SiteStore::at(&building.store()).publish_as_a_person(&time_zone_row(), &row);
    let _copy = building.gets_zones(LATER);
    let (entries, lines) = building.start_and_stop().await;
    let now = ["system", LATER, "system_is_newer"];
    let bundled = bundled();
    let changed = entry(CHICAGO, now, Some(["bundled", bundled.as_str()]));
    assert_eq!(entries, [changed]);
    let words = format!(
        "INFO {LINE} zone={CHICAGO} source=\"system\" release={LATER} reason=\"system_is_newer\""
    );
    assert_eq!(lines, [words]);

    let log = Log::new();
    let node = building.start("first").await;
    let says = format!(
        "WARN the site keeps its time zone, and the one of the node file is not used; if that of the site is right, take \
         `time_zone` out of the file of_the_file=\"Asia/Tokyo\" of_the_site=\"{CHICAGO}\" why=\"somebody else has set that \
         of the site\""
    );
    assert_eq!(log.with("the site keeps its time zone"), [says]);
    let is_theirs = "this site revision is in force revision=2 published_by=\"somebody else\"";
    assert_eq!(log.with(is_theirs).len(), 1);
    assert!(node.node.stop().await.is_in_order());
}

/// Another zone, and another reason for the same copy, are no other zone data.
#[tokio::test(start_paused = true)]
async fn the_first_start_and_each_one_with_another_source_or_release_have_one_entry_of_the_zone_data()
 {
    let mut building = Building::new().await;
    let bundled = bundled();
    let bundled = bundled.as_str();
    let (entries, lines) = building.start_and_stop().await;
    let first = entry("Etc/UTC", ["bundled", bundled, "no_system_files"], None);
    assert_eq!(entries, [first]);
    let words = format!(
        "INFO {LINE} zone=Etc/UTC source=\"bundled\" release={bundled} reason=\"no_system_files\""
    );
    assert_eq!(lines, [words]);
    // It is stored with the number of the start, right behind the entry of that.
    let kinds = "SELECT concat_ws(' ', start, kind, actor = subject) FROM base_journal ORDER BY sequence LIMIT 2";
    let expected = ["1 node.process.started 1", "1 node.zone_data.changed 1"];
    assert_eq!(ask(&building, kinds), expected);
    assert_eq!(building.start_and_stop().await.0, [json!(null); 0]);

    building.is_in(CHICAGO);
    let copy = building.gets_zones(EARLIER);
    let (entries, lines) = building.start_and_stop().await;
    assert_eq!(entries, [json!(null); 0]);
    assert!(
        lines[0].contains("zone=America/Chicago source=\"bundled\""),
        "{lines:?}"
    );
    assert!(
        lines[0].ends_with("reason=\"system_is_older\""),
        "{lines:?}"
    );

    for (release, before) in [
        (LATER, ["bundled", bundled]),
        (LATEST, ["system", LATER]),
        // An older one in the place of a newer one is another one too.
        (LATER, ["system", LATEST]),
    ] {
        copy.is_of(release);
        let changed = entry(
            CHICAGO,
            ["system", release, "system_is_newer"],
            Some(before),
        );
        assert_eq!(building.start_and_stop().await.0, [changed]);
        assert_eq!(building.start_and_stop().await.0, [json!(null); 0]);
    }

    // The list of the copy still has the name of the zone, and there is no file.
    fs::remove_file(copy.0.join(CHICAGO)).unwrap();
    let (entries, lines) = building.start_and_stop().await;
    let changed = entry(
        CHICAGO,
        ["bundled", bundled, "file_missing"],
        Some(["system", LATER]),
    );
    assert_eq!(entries, [changed]);
    let (entries, again) = building.start_and_stop().await;
    assert_eq!(entries, [json!(null); 0]);
    let words = format!(
        "WARN {LINE}, and the zone data of the operating system cannot be used for it zone={CHICAGO} \
         source=\"bundled\" release={bundled} reason=\"file_missing\""
    );
    assert_eq!([lines, again].concat(), [&*words, &*words]);
}

/// There are more entries in between than anybody walks through at a start, and none of them has the zone data.
#[tokio::test(start_paused = true)]
async fn a_hundred_starts_and_a_thousand_entries_later_the_zone_data_is_held_against_the_right_entry()
 {
    let mut building = Building::new().await;
    building.is_in(CHICAGO);
    let copy = building.gets_zones(LATER);
    assert_eq!(building.start_and_stop().await.0.len(), 1);
    building.journals_a_hundred_starts_and_a_thousand_entries();
    assert_eq!(building.start_and_stop().await.0, [json!(null); 0]);
    copy.is_of(LATEST);
    let changed = entry(
        CHICAGO,
        ["system", LATEST, "system_is_newer"],
        Some(["system", LATER]),
    );
    assert_eq!(building.start_and_stop().await.0, [changed]);
    // The newest one has a high number by now, and the one with a low number says something else.
    assert_eq!(building.start_and_stop().await.0, [json!(null); 0]);
}

/// The newest entry of the zone data is altered, or the disk has lost the page that it is on. Nobody knows what was in use
/// then, so nothing can be said to be unchanged.
#[tokio::test(start_paused = true)]
async fn a_newest_entry_that_cannot_be_read_is_followed_by_one_new_entry_and_the_next_start_goes_by_that()
 {
    for is_lost in [false, true] {
        let mut building = Building::new().await;
        building.is_in(CHICAGO);
        let copy = building.gets_zones(LATER);
        assert_eq!(building.start_and_stop().await.0.len(), 1);
        // So that the entry has its page with none that the next start needs.
        for _ in 0..4 {
            building.start_and_stop().await;
        }
        match is_lost {
            false => building.damage(
                "UPDATE base_journal SET body = replace(body, '9999a', '9998a') WHERE kind = 'node.zone_data.changed'",
            ),
            true => building.lose_the_page_of(b"{\"zone\":"),
        }
        let mut anew = entry(CHICAGO, ["system", LATER, "system_is_newer"], None);
        anew["previous_unreadable"] = json!(true);
        assert_eq!(building.start_and_stop().await.0, [anew], "{is_lost}");
        assert_eq!(
            building.start_and_stop().await.0,
            [json!(null); 0],
            "{is_lost}"
        );
        copy.is_of(LATEST);
        let changed = entry(
            CHICAGO,
            ["system", LATEST, "system_is_newer"],
            Some(["system", LATER]),
        );
        assert_eq!(building.start_and_stop().await.0, [changed], "{is_lost}");
    }
}

/// The journal has room for one more entry, which is that of the start. So the store takes a start with the same zone data,
/// and refuses one with other data as a whole.
#[tokio::test(start_paused = true)]
async fn a_store_that_does_not_take_the_entry_of_the_zone_data_refuses_the_start_and_counts_none() {
    let mut building = Building::new().await;
    building.is_in(CHICAGO);
    let copy = building.gets_zones(LATER);
    assert_eq!(building.start_and_stop().await.0.len(), 1);
    let last = i64::MAX - 1;
    building.damage(&format!(
        "UPDATE base_journal SET sequence = {last} WHERE sequence = (SELECT max(sequence) FROM base_journal)"
    ));
    copy.is_of(LATEST);
    let not_started = building.try_start("first").await.err().unwrap();
    let StartFailed::NotCounted(ChangeError::NotStored(NotCounted::Entry(why))) = &not_started.why
    else {
        panic!("{:?}", not_started.why);
    };
    assert_eq!(*why, NotAppended::NoNumberLeft);
    drop(not_started);
    let of_the_start = "SELECT 'counted' FROM base_start WHERE start > 1 \
                        UNION ALL SELECT kind FROM base_journal WHERE start > 1";
    assert_eq!(ask(&building, of_the_start), [""; 0]);

    copy.is_of(LATER);
    let node = building.start("first").await;
    assert_eq!(
        ask(&building, of_the_start),
        ["counted", "node.process.started"]
    );
    // There is no number left for the entry of the stop.
    assert!(!node.node.stop().await.is_in_order());
}

/// The zone and the name of its release would be of two copies if the start looked again.
#[tokio::test(start_paused = true)]
async fn a_start_uses_the_zone_data_of_the_check_whatever_the_operating_system_has_got_since() {
    let mut building = Building::new().await;
    building.is_in(CHICAGO);
    let copy = building.gets_zones(LATER);
    let checked = building.configuration();
    copy.is_of(LATEST);
    let log = Log::new();
    let (ask, asked) = watch::channel(false);
    let node = building
        .start_from(checked, "first", building.connect(), ask, asked)
        .await;
    assert!(node.unwrap().node.stop().await.is_in_order());
    let first = entry(CHICAGO, ["system", LATER, "system_is_newer"], None);
    assert_eq!(building.entries_after("0", KIND), [first]);
    let lines = log.with(LINE);
    assert!(
        lines.len() == 1 && lines[0].contains("release=9999a"),
        "{lines:?}"
    );
}

/// Somebody can put the file of the zone right. There is nothing to do about a copy that is only older.
#[test]
fn the_log_warns_of_a_file_that_keeps_the_zone_data_of_the_operating_system_out_of_use() {
    let folder = Folder::new();
    let copy =
        |name: &str, release: &str| MadeUpZones::at(folder.0.join(name), release, &[CHICAGO]);
    let (missing, long, wrong) = (
        copy("missing", LATER),
        copy("long", LATER),
        copy("wrong", LATER),
    );
    fs::remove_file(missing.0.join(CHICAGO)).unwrap();
    long.put(CHICAGO, &vec![0; 64 * 1024 + 1]);
    wrong.put(CHICAGO, b"no zone file");
    let unreadable = copy("unreadable", LATER);
    fs::remove_file(unreadable.0.join(CHICAGO)).unwrap();
    fs::create_dir(unreadable.0.join(CHICAGO)).unwrap();
    for (zones, level, source, reason) in [
        (
            copy("newer", LATER).zones(),
            "INFO",
            "system",
            "system_is_newer",
        ),
        (
            copy("same", &bundled()).zones(),
            "INFO",
            "bundled",
            "same_release",
        ),
        (
            copy("older", EARLIER).zones(),
            "INFO",
            "bundled",
            "system_is_older",
        ),
        (
            copy("unnamed", "?").zones(),
            "INFO",
            "bundled",
            "no_release_declared",
        ),
        (none(), "INFO", "bundled", "no_system_files"),
        (missing.zones(), "WARN", "bundled", "file_missing"),
        (long.zones(), "WARN", "bundled", "file_too_large"),
        (wrong.zones(), "WARN", "bundled", "file_does_not_parse"),
        (unreadable.zones(), "WARN", "bundled", "unreadable"),
    ] {
        let log = Log::new();
        tell(&choose(&ZoneName::new(CHICAGO).unwrap(), &zones).unwrap());
        let lines = log.with("");
        let [line] = &lines[..] else {
            panic!("{lines:?}");
        };
        assert!(line.starts_with(&format!("{level} {LINE}")), "{line}");
        let has = format!("source={source:?} release=");
        assert!(
            line.contains(&has) && line.ends_with(&format!("reason={reason:?}")),
            "{line}"
        );
    }
}
