//! What a start makes of the node file: a site revision, by which every part runs.

use std::pin::pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use kelva_base::store::Store;
use kelva_base::store::faults::At;
use kelva_bench_device::Point as Simulated;
use kelva_model::section::Section;
use serde_json::json;
use tokio::select;
use tokio::sync::watch;
use tokio::task::yield_now;
use tokio::time::{Instant, advance, sleep};
use tracing::subscriber::DefaultGuard;

use super::building::{Building, Log, ON, SECOND, fan, on_each_line};
use super::counting::{ask, refused};
use super::failing::assert_the_next_start_goes_on;
use super::recording::runs_before;
use super::site_store::SiteStore;
use crate::configuration::{Wanted, rows_of, time_zone_row};
use crate::head::{LONGEST_QUESTION, NoHead};
use crate::node::StartFailed;

const FAN: Simulated = Simulated::SupplyFanCommand;
const IN_FORCE: &str = "this site revision is in force";
pub const HAS_CHANGED: &str = "the node file has changed the site";

/// How many starts, entries of the journal, site revisions and drafts the store has.
pub fn stored(building: &Building) -> [String; 4] {
    [
        "base_start",
        "base_journal",
        "model_revision",
        "model_draft",
    ]
    .map(|table| count(building, table))
}

/// How many rows the store has of these.
pub fn count(building: &Building, of: &str) -> String {
    ask(building, &format!("SELECT count(*) || '' FROM {of}")).concat()
}

/// Why a start had no head to run by.
pub fn no_head(why: StartFailed) -> NoHead {
    match why {
        StartFailed::Head(why) => *why,
        other => panic!("{other:?}"),
    }
}

/// Makes the store of a stopped node one that the build before has left: no start had published anything then.
pub fn leave_no_site_revision(building: &Building) {
    let store = rusqlite::Connection::open(building.store()).unwrap();
    let done = store.execute_batch(
        "DROP TABLE model_draft_change; DROP TABLE model_draft; DROP TABLE model_revision;
         DROP TABLE model_revision_part; DROP TABLE model_section_part; DELETE FROM base_journal WHERE kind GLOB 'model.*'",
    );
    done.unwrap();
}

impl Building {
    /// The file says this from now on, and all the rest as at first.
    pub fn says(&mut self, edits: &[(&str, &str)]) {
        let edits = edits.iter();
        let edits = edits.map(|(old, new)| ((*old).to_owned(), (*new).to_owned()));
        self.edits = edits.collect();
    }

    /// What is left of a start with this file that was killed before it had published its draft.
    fn leave_a_draft(&self) {
        let mut store = SiteStore::at(&self.store());
        let head = store.head(&Section::ALL);
        let wanted = Wanted::of(&self.configuration(), head, None).unwrap();
        let _ = store.plan(&wanted.difference);
    }

    /// Nobody can read the site revisions any more.
    fn damage_the_head(&self) {
        self.set_each_document("document || ' '");
    }

    fn repair_the_head(&self) {
        self.set_each_document("rtrim(document)");
    }

    fn set_each_document(&self, to: &str) {
        let store = rusqlite::Connection::open(self.store()).unwrap();
        let sql = format!("UPDATE model_section_part SET document = {to}");
        assert!(store.execute(&sql, []).unwrap() > 0);
    }
}

/// The log names the file that has published, by what `shasum -a 256` says of it.
#[tokio::test(start_paused = true)]
async fn a_start_publishes_what_the_file_changes_on_the_site_and_nothing_else() {
    let mut building = Building::new().await;
    let fan = format!("points = [\"{}\", ", fan());
    let unit = "kind = \"number\"\nunit = \"DEG_C\"";
    let same_unit = "# In the shade.\nunit = \"DEG_C\"\nkind = \"number\"";
    let of_no_revision = [
        ("port = 47808", "port = 47809"),
        ("demand = 10", "demand = 9"),
        (&*fan, "points = ["),
        ("127.0.0.1:8080", "127.0.0.1:8081"),
    ];
    let name = [("Supply fan status", "Proof of the fan")];
    // What is in the file, how many site revisions there are after the start, and whether it has published the last one.
    let starts: [(&[_], u32, bool); 7] = [
        (&[], 1, true),
        (&[], 1, false),
        (&[(unit, same_unit)], 1, false),
        (&of_no_revision, 1, false),
        (&name, 2, true),
        (&[], 3, true),
        (&[], 3, false),
    ];
    let mut published_by = None;
    for (edits, revisions, publishes) in starts {
        building.says(edits);
        let file = building.configuration();
        if publishes {
            published_by = Some(file.file());
        }
        let log = Log::new();
        let node = building.start("first").await;
        assert!(node.node.stop().await.is_in_order());
        let changes = log.with(HAS_CHANGED);
        assert_eq!(changes.len(), usize::from(publishes), "{edits:?}");
        let file_of_it = published_by.unwrap();
        let says = format!(
            "INFO {IN_FORCE} revision={revisions} published_by=\"the node file\" file={file_of_it}"
        );
        assert_eq!(log.with(IN_FORCE), [says], "{edits:?}");
        let of = [
            "model_revision",
            "base_journal WHERE kind = 'model.revision.published'",
            "model_draft",
        ];
        let expected = revisions.to_string();
        assert_eq!(of.map(|it| count(&building, it)), [&*expected; 3]);
        assert_eq!(count(&building, "model_draft WHERE state = 'open'"), "0");
        let head = SiteStore::at(&building.store()).head(&Section::ALL);
        assert_eq!(*head.rows(), rows_of(file.site()).unwrap(), "{edits:?}");
    }
}

/// The draft and the revision are the node file's, and not of the node or of the one who writes the fault events: what the
/// file has published it may change again.
#[tokio::test(start_paused = true)]
async fn the_entries_of_a_publication_name_the_node_file_as_the_one_who_acts() {
    let building = Building::new().await;
    let node = building.start("first").await;
    assert!(node.node.stop().await.is_in_order());
    let by = "SELECT concat_ws(' ', kind, code) FROM base_journal LEFT JOIN base_service ON id = actor \
              WHERE kind GLOB 'model.*' ORDER BY sequence";
    let expected = [
        "model.draft.opened node_file",
        "model.revision.published node_file",
    ];
    assert_eq!(ask(&building, by), expected);
}

/// The guide says how: the file of before did not name the zone, so the site keeps the one that came after it.
#[tokio::test(start_paused = true)]
async fn the_former_time_zone_comes_back_only_when_the_file_names_it() {
    let mut building = Building::new().await;
    for (zone, revisions, says) in [
        (None, "1", "Etc/UTC"),
        (Some("America/Chicago"), "2", "America/Chicago"),
        (None, "2", "America/Chicago"),
        (Some("Etc/UTC"), "3", "Etc/UTC"),
    ] {
        building.says(&[]);
        if let Some(zone) = zone {
            building.is_in(zone);
        }
        let log = Log::new();
        let node = building.start("first").await;
        assert!(node.node.stop().await.is_in_order());
        assert_eq!(count(&building, "model_revision"), revisions, "{zone:?}");
        let line = format!("the site has its time zone zone={says} ");
        assert_eq!(log.with(&line).len(), 1, "{zone:?}");
    }
}

/// Nobody releases what a killed node has on the equipment, and the build before had no site revisions.
#[tokio::test(start_paused = true)]
async fn a_publication_and_its_reverse_leave_the_claim_of_an_operator_and_send_nothing_anew() {
    let (mut building, node) = Building::with_node().await;
    let claim = node.turn_on_the_fan().await;
    node.crash().await;
    leave_no_site_revision(&building);
    let of_the_claim = "SELECT concat_ws(' ', claim, sequence) FROM points_claim";
    let ledger = ask(&building, of_the_claim);
    let edits = [("Supply fan command", "Fan")];
    for (revisions, edits) in [("1", &[][..]), ("2", &edits), ("3", &[])] {
        building.says(edits);
        let node = building.start("first").await;
        let path = format!("/api/v0/claims/{claim}");
        let mut state = json!(null);
        for _ in 0..300 {
            state = node.api.get(&path).await.1["state"]["is"].take();
            if state == "applied" {
                break;
            }
            sleep(SECOND / 10).await;
        }
        assert_eq!(state, "applied", "{edits:?}");
        assert_eq!(building.slot(FAN).await, Some(ON));
        assert_eq!(count(&building, "model_revision"), revisions);
        assert_eq!(ask(&building, of_the_claim), ledger);
        assert_eq!(building.writes(), 1, "{edits:?}");
        if revisions == "3" {
            assert!(node.node.stop().await.is_in_order());
            assert_eq!(building.slot(FAN).await, None);
        } else {
            node.crash().await;
        }
    }
}

/// The start after that runs, and says of the run before what it would have said without the refused ones.
#[tokio::test(start_paused = true)]
async fn a_head_that_no_node_can_run_by_refuses_the_start_before_it_is_counted() {
    let (building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    building.damage_the_head();
    let before = stored(&building);
    let why = refused(&building).await;
    assert!(matches!(no_head(why), NoHead::NotRead(_)));
    building.repair_the_head();
    assert_eq!(stored(&building), before);
    let node = building.start("first").await;
    let before = runs_before(&building).pop().unwrap();
    assert_eq!(before["ended"], "stopped", "{before}");
    assert!(node.node.stop().await.is_in_order());

    // One that another version of the node has published.
    let pump = (Section::Model, json!({ "pump": { "P1": {} } }));
    SiteStore::at(&building.store()).put(&[pump]);
    let before = stored(&building);
    let why = refused(&building).await;
    assert!(matches!(no_head(why), NoHead::NotWanted { .. }));
    assert_eq!(stored(&building), before);
}

/// Only command authority releases, and a start that is refused does not come to it. So nothing may forget the claim.
#[tokio::test(start_paused = true)]
async fn a_refused_start_leaves_the_value_of_a_killed_node_and_its_claim_to_the_next_good_one() {
    let (building, node) = Building::with_node().await;
    let claim = node.turn_on_the_fan().await;
    node.crash().await;
    let ledger = building.ledger();
    assert_eq!(ledger, ["applied - - -"]);
    building.damage_the_head();
    for _ in 0..2 {
        let why = refused(&building).await;
        assert!(matches!(no_head(why), NoHead::NotRead(_)));
        assert_eq!(building.slot(FAN).await, Some(ON));
        assert_eq!(building.ledger(), ledger);
    }
    building.repair_the_head();
    // It has the claim as before, and releases it when it stops.
    assert_the_next_start_goes_on(&building, &claim).await;
}

/// Nobody can use such a draft, and nobody can take it away either.
#[tokio::test(start_paused = true)]
async fn a_start_says_that_a_draft_of_an_earlier_one_was_altered_and_runs() {
    let (mut building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    building.says(&[("Supply fan status", "Proof of the fan")]);
    building.leave_a_draft();
    let by_hand = rusqlite::Connection::open(building.store()).unwrap();
    let altered = "UPDATE model_draft SET title = '' WHERE state = 'open'";
    assert_eq!(by_hand.execute(altered, []), Ok(1));
    drop(by_hand);
    let log = Log::new();
    let node = building.start("first").await;
    let says = log.with("WARN open drafts of the node file are not as the node has stored them");
    assert!(says.len() == 1 && says[0].ends_with("drafts=1"), "{says:?}");
    assert_eq!(count(&building, "model_revision"), "2");
    assert!(node.node.stop().await.is_in_order());
}

/// The next start has nothing to publish then, and nobody else would ever take that draft away.
#[tokio::test(start_paused = true)]
async fn the_draft_of_a_killed_start_goes_also_when_the_file_says_the_same_as_before_again() {
    let (mut building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    building.says(&[("Supply fan status", "Proof of the fan")]);
    building.leave_a_draft();
    let open = "model_draft WHERE state = 'open'";
    assert_eq!(count(&building, open), "1");
    building.says(&[]);
    let node = building.start("first").await;
    assert_eq!(count(&building, open), "0");
    assert_eq!(count(&building, "model_revision"), "1");
    assert!(node.node.stop().await.is_in_order());
}

/// Whoever asks for a stop then has a node that does nothing more, and the next start does it.
#[tokio::test(start_paused = true)]
async fn a_start_that_is_told_to_stop_when_it_is_counted_publishes_nothing() {
    let building = Building::new().await;
    let (ask, asked) = watch::channel(false);
    let stops = ask.clone();
    let guard = on_each_line(move |line| {
        if line.contains("this start has its number") {
            stops.send_replace(true);
        }
    });
    let start = building.start_with("first", building.connect(), ask, asked);
    let why = start.await.err().unwrap().why;
    drop(guard);
    assert!(matches!(why, StartFailed::Asked), "{why:?}");
    let of_the_site = ["model_revision", "model_draft"].map(|table| count(&building, table));
    assert_eq!(of_the_site, ["0", "0"]);
    let node = building.start("first").await;
    assert_eq!(count(&building, "model_revision"), "1");
    assert!(node.node.stop().await.is_in_order());
}

/// It has its number by then and has started no other part, so its end has an entry, as that of every start that fails later.
#[tokio::test(start_paused = true)]
async fn a_start_that_somebody_overtakes_does_not_run_and_the_next_one_runs_by_what_they_published()
{
    let mut building = Building::new().await;
    let node = building.start("first").await;
    assert!(node.node.stop().await.is_in_order());
    building.says(&[("Supply fan status", "Proof of the fan")]);
    let theirs = Mutex::new(SiteStore::at(&building.store()));
    let sent = building.link.sent_by_node().len();
    let guard = on_each_line(move |line| {
        if line.contains("this start has its number") {
            let zone = json!({ "value": "Asia/Tokyo" });
            let mut theirs = theirs.lock().unwrap();
            theirs.publish_as_a_person(&time_zone_row(), &zone);
        }
    });
    let why = building.try_start("first").await.err().unwrap().why;
    drop(guard);
    assert!(matches!(no_head(why), NoHead::NotAsWorkedOut));
    assert_eq!(building.link.sent_by_node().len(), sent);

    let log = Log::new();
    let node = building.start("first").await;
    let before = runs_before(&building).pop().unwrap();
    assert_eq!(before["ended"], "stopped", "{before}");
    assert_eq!(
        log.with("revision=3 published_by=\"the node file\"").len(),
        1
    );
    assert_eq!(
        log.with("the site has its time zone zone=Asia/Tokyo").len(),
        1
    );
    assert!(node.node.stop().await.is_in_order());
}

/// What a start asks the store and does not wait for.
#[derive(Clone, Copy, Debug)]
enum Question {
    WhoSetTheZone,
    WhoDecided,
}

/// A thread that looks for the answer to a question and hangs, until this is dropped.
struct Hanging {
    has_come: Receiver<()>,
    lines: Arc<Mutex<Vec<String>>>,
    _lets_go: Sender<()>,
    _guard: DefaultGuard,
    _store: Store,
}

impl Question {
    /// A building whose next start asks this.
    async fn building(self) -> Building {
        let mut building = Building::new().await;
        if matches!(self, Self::WhoSetTheZone) {
            building.is_in("America/Chicago");
            let node = building.start("first").await;
            assert!(node.node.stop().await.is_in_order());
            building.is_in("America/Denver");
        }
        building
    }

    /// Has the next start wait for the answer.
    fn hangs(self, building: &Building) -> Hanging {
        let (comes, has_come) = channel();
        let (lets_go, held) = channel::<()>();
        // The first reading of a start is that of the head, and the next is the first question.
        let left = Arc::new(AtomicUsize::new(match self {
            Self::WhoSetTheZone => 2,
            Self::WhoDecided => usize::MAX,
        }));
        let (counts, ends) = (Arc::clone(&left), Mutex::new((comes, held)));
        let store = Store::open(&building.store()).unwrap();
        store.put_in(At::TheReading, move || {
            if counts.fetch_sub(1, Ordering::SeqCst) == 1 {
                let (comes, held) = &*ends.lock().unwrap();
                comes.send(()).unwrap();
                let _ = held.recv();
            }
        });
        let lines = Arc::new(Mutex::new(Vec::new()));
        let all = Arc::clone(&lines);
        let guard = on_each_line(move |line| {
            if matches!(self, Self::WhoDecided) && line.contains(IN_FORCE) {
                left.store(1, Ordering::SeqCst);
            }
            all.lock().unwrap().push(line.to_owned());
        });
        Hanging {
            has_come,
            lines,
            _lets_go: lets_go,
            _guard: guard,
            _store: store,
        }
    }
}

/// Does `work` while a thread hangs, which keeps Tokio's clock from going on by itself. It goes on by `step` in each hundredth
/// of a second.
pub async fn beside_a_hanging_thread<T>(step: Duration, work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    loop {
        thread::sleep(SECOND / 100);
        select! {
            biased;
            done = &mut work => return done,
            () = advance(step) => {}
        }
    }
}

/// The thread hangs until the node has stopped.
#[tokio::test(start_paused = true)]
async fn a_question_that_gets_no_answer_holds_up_neither_the_start_nor_the_stop() {
    let cases = [
        (Question::WhoSetTheZone, "the site keeps its time zone"),
        (
            Question::WhoDecided,
            "the store gets the node file of this start",
        ),
    ];
    for (question, says) in cases {
        let building = question.building().await;
        let hanging = question.hangs(&building);
        let began = Instant::now();
        let node = beside_a_hanging_thread(SECOND / 20, building.start("first")).await;
        hanging.has_come.try_recv().unwrap();
        assert!(began.elapsed() >= LONGEST_QUESTION, "{question:?}");
        let lines = std::mem::take(&mut *hanging.lines.lock().unwrap());
        let told = lines.iter().filter(|line| line.contains(says));
        let told: Vec<_> = told.collect();
        let [told] = told[..] else {
            panic!("{lines:#?}");
        };
        assert!(told.contains("it takes longer than 10 s"), "{told}");
        let stopped = beside_a_hanging_thread(SECOND / 20, node.node.stop()).await;
        assert!(stopped.is_in_order(), "{question:?}: {stopped:?}");
    }
}

/// Without a look at the stop, both would go on for the ten seconds of a question.
#[tokio::test(start_paused = true)]
async fn a_stop_ends_a_start_that_waits_for_an_answer_at_once() {
    for (question, revisions) in [
        (Question::WhoSetTheZone, ["1", "2"]),
        (Question::WhoDecided, ["1", "1"]),
    ] {
        let building = question.building().await;
        let hanging = question.hangs(&building);
        let (ask, asked) = watch::channel(false);
        let start = building.start_with("first", building.connect(), ask.clone(), asked);
        let mut start = pin!(start);
        let asks = async {
            while hanging.has_come.try_recv().is_err() {
                thread::sleep(SECOND / 1000);
                yield_now().await;
            }
        };
        select! {
            biased;
            started = &mut start => panic!("{question:?}: {:?}", started.err()),
            () = asks => {}
        }
        ask.send_replace(true);
        let began = Instant::now();
        let not_started = beside_a_hanging_thread(SECOND / 100, start).await;
        let why = not_started.err().unwrap().why;
        assert!(matches!(why, StartFailed::Asked), "{question:?}: {why:?}");
        assert!(began.elapsed() < LONGEST_QUESTION, "{question:?}");
        assert_eq!(count(&building, "model_revision"), revisions[0]);
        drop(hanging);

        let node = building.start("first").await;
        assert_eq!(count(&building, "model_revision"), revisions[1]);
        let before = runs_before(&building).pop().unwrap();
        assert_eq!(before["ended"], "stopped", "{question:?}: {before}");
        assert!(node.node.stop().await.is_in_order());
    }
}
