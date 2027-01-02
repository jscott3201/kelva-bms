//! That the store lists whoever reads the journal, at each step of it.

use std::mem::take;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use super::super::export::{ITS_OWN_ROW, question};
use super::*;

/// For each step that SQLite has taken, who read the store for the longest time then.
type Steps = Arc<Mutex<Vec<Option<&'static str>>>>;

fn watch(store: &Store, connection: &mut Connection) -> Steps {
    let (store, steps) = (store.clone(), Steps::default());
    let seen = Arc::clone(&steps);
    let sees = move || {
        let oldest = store.read_times().oldest;
        seen.lock().unwrap().push(oldest.map(|read| read.by));
        false
    };
    connection.progress_handler(1, Some(sees)).unwrap();
    steps
}

/// How many steps of these no reading had. All others had one of `by`.
fn outside(steps: &Steps, by: &str) -> usize {
    let steps = take(&mut *steps.lock().unwrap());
    let named: Vec<_> = steps.iter().flatten().collect();
    assert!(named.len() > 20, "{} of {}", named.len(), steps.len());
    assert!(named.iter().all(|it| **it == by), "{by}: {named:?}");
    steps.len() - named.len()
}

/// SQLite takes steps to prepare a statement too, and those may be outside of a reading. To run one there would take more.
#[test]
fn a_check_an_export_and_a_page_run_nothing_outside_of_a_reading_that_has_the_name_of_the_reader() {
    let folder = stored(&[full(), bare(), full()]);
    let (store, _writer) = open(&folder);
    let mut reader = open_to_read(&folder.file(), "checker", &TABLES).unwrap();
    let steps = watch(&store, reader.connection());
    let mut to_prepare = |questions: &[String]| {
        let connection = reader.connection();
        Entries::of(connection).unwrap();
        for question in questions {
            connection.prepare(question).unwrap();
        }
        take(&mut *steps.lock().unwrap()).len()
    };
    let of_one = Filter {
        entity: Some(Subject::of(id::<crate::id::kind::Device>(3))),
        ..Filter::default()
    };
    let for_a_check = to_prepare(&[]);
    let filters = [Filter::default(), of_one].map(|filter| {
        let questions = [vec![question(ITS_OWN_ROW)], filter.questions()].concat();
        let prepares = to_prepare(&questions);
        (filter, prepares)
    });

    assert_eq!(check_by(&reader).breaks, []);
    assert_eq!(outside(&steps, "checker"), for_a_check);
    for (filter, prepares) in filters {
        let done = export(&reader, &filter, Format::Csv, &mut Vec::new());
        assert_eq!(done.unwrap(), 3);
        assert_eq!(outside(&steps, "checker"), prepares, "{filter:?}");
    }
    let mut follower = Reader::open(&folder.file(), "follower").unwrap();
    let steps = watch(&store, follower.connection());
    // Before each reading the store has it forget its pages.
    let forgets = "PRAGMA shrink_memory; PRAGMA shrink_memory;";
    follower.connection().execute_batch(forgets).unwrap();
    let forgets = take(&mut *steps.lock().unwrap()).len();
    let beginning = follower.beginning().unwrap();
    let page = follower.page(beginning, NonZeroUsize::MAX).unwrap();
    assert_eq!(page.entries.len(), 3);
    assert_eq!(outside(&steps, "follower"), forgets);
}
