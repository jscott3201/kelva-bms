//! What the log says of whoever reads the store for long.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use kelva_base::store::{
    ReadTime, Reader, Shape, Store, StoreError, open_to_read, open_to_read_for_long,
};

use super::building::{Building, Folder, Log, SECOND, until};
use crate::node::health::tell_long_reads;

const SHAPE: Shape = Shape {
    name: "node_filler",
    table: "CREATE TABLE node_filler (x INTEGER) STRICT",
    indexes: &[],
};

const LINE: &str = "WARN a part of the node read the store for long";

/// What the looks of a node say of the readers of a store, in which every reading is a long one.
struct Looks {
    store: Store,
    /// What the look before has found.
    last: Vec<ReadTime>,
    folder: Folder,
}

impl Looks {
    fn new() -> Self {
        let folder = Folder::new();
        let store = Store::open(&folder.store()).unwrap();
        drop(store.writer(&[SHAPE]).unwrap());
        Self {
            store,
            last: Vec::new(),
            folder,
        }
    }

    fn reader(&self, by: &'static str) -> Reader {
        open_to_read(&self.folder.store(), by, &[SHAPE]).unwrap()
    }

    /// The crate in each line of the next look.
    fn look(&mut self) -> Vec<String> {
        let log = Log::new();
        let now = self.store.read_times().long;
        tell_long_reads(&self.last, &now);
        self.last = now;
        let by = |line: String| line.split('"').nth(1).unwrap().to_owned();
        log.with("").into_iter().map(by).collect()
    }
}

fn read(reader: &Reader, times: u32) {
    for _ in 0..times {
        reader.read(|_| Ok::<_, StoreError>(())).unwrap();
    }
}

#[test]
fn a_long_read_has_one_line_when_it_is_over_before_the_look_and_when_it_was_told_before_its_end() {
    let mut looks = Looks::new();
    let (model, faults) = (looks.reader("model"), looks.reader("faults"));
    looks.store.a_long_read_is(Duration::ZERO);
    read(&model, 1);
    assert_eq!(looks.look(), ["model"]);
    assert!(looks.look().is_empty());
    let during = faults.read(|_| Ok::<_, StoreError>([looks.look(), looks.look()]));
    assert_eq!(during.unwrap(), [vec!["faults".to_owned()], vec![]]);
    assert!(looks.look().is_empty());
}

#[test]
fn of_the_long_reads_between_two_looks_the_last_thirty_two_have_a_line_and_one_on_purpose_has_none()
{
    let mut looks = Looks::new();
    let (first, model) = (looks.reader("first"), looks.reader("model"));
    looks.store.a_long_read_is(Duration::ZERO);
    read(&first, 1);
    read(&model, 32);
    assert_eq!(looks.look(), ["model"; 32]);
    read(&first, 1);
    let check = open_to_read_for_long(&looks.folder.store(), "check", &[SHAPE]).unwrap();
    read(&check, 32);
    assert_eq!(looks.look(), ["first"]);
}

/// The store gives a higher number to the one that began later. So the highest number that was told says nothing of the rest.
#[test]
fn a_read_that_is_told_after_one_that_began_later_has_its_line_and_each_has_the_time_of_the_look() {
    let read = |number, by, seconds: u32| ReadTime {
        number,
        by,
        lasts: seconds * SECOND,
    };
    let [model, faults] = ["model", "faults"].map(|by| format!("{LINE} by=\"{by}\" read_s=6"));
    let looks = [
        (vec![], vec![]),
        (vec![read(9, "faults", 6)], vec![&faults]),
        (vec![read(9, "faults", 7)], vec![]),
        (
            vec![read(9, "faults", 7), read(4, "model", 6)],
            vec![&model],
        ),
        (vec![read(9, "faults", 7), read(4, "model", 8)], vec![]),
        // 32 others are over since.
        (vec![read(4, "model", 9)], vec![]),
        // One more of a crate that still has an earlier one there.
        (
            vec![read(4, "model", 9), read(12, "model", 6)],
            vec![&model],
        ),
    ];
    let mut before = Vec::new();
    for (number, (now, lines)) in looks.into_iter().enumerate() {
        let log = Log::new();
        tell_long_reads(&before, &now);
        assert_eq!(
            log.with("").iter().collect::<Vec<_>>(),
            lines,
            "look {number}"
        );
        before = now;
    }
}

#[tokio::test(start_paused = true)]
async fn a_node_has_one_line_for_a_long_read_of_its_store_and_the_oldest_is_in_its_health() {
    let log = Log::new();
    let (building, mut node) = Building::with_node().await;
    // The store of the node: a process has one for each file.
    let store = Store::open(&building.store()).unwrap();
    drop(store.writer(&[SHAPE]).unwrap());
    let reader = open_to_read(&building.store(), "somebody", &[SHAPE]).unwrap();
    store.a_long_read_is(Duration::ZERO);
    let (goes, may_go) = mpsc::channel::<()>();
    let reads = thread::spawn(move || {
        reader.read(|_| {
            let _ = may_go.recv();
            Ok::<_, StoreError>(())
        })
    });
    until("it is in the health", || {
        let oldest = node.node.health().read_times.oldest;
        oldest.is_some_and(|read| read.by == "somebody")
    })
    .await;
    node.run_for(3).await;
    let line = format!("{LINE} by=\"somebody\" ");
    assert_eq!(log.with(&line).len(), 1);
    drop(goes);
    reads.join().unwrap().unwrap();
    node.run_for(3).await;
    assert_eq!(log.with(&line).len(), 1);
    drop(store);
    node.end().await;
}

/// It reads tables of the runtime. A name that was worked out from those would blame the wrong part.
#[tokio::test(start_paused = true)]
async fn what_a_start_reads_of_the_binding_is_read_by_the_node() {
    let (building, node) = Building::with_node().await;
    node.end().await;
    let store = Store::open(&building.store()).unwrap();
    store.a_long_read_is(Duration::ZERO);
    let node = building.start("second").await;
    let long = store.read_times().long;
    let by_the_node = long.iter().filter(|read| read.by == "node").count();
    // What the head runs by and what the recorder is to store each open a reader, which looks at the tables first, and read
    // the newest binding with it. The other two are readings of the node's own entries with a writer.
    assert_eq!(by_the_node, 6, "{long:?}");
    drop(store);
    node.end().await;
}
