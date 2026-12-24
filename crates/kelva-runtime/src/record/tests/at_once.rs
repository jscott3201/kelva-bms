//! That two threads that take the same rule in at once leave one program with one revision.

use std::sync::Barrier;
use std::thread;

use super::*;

#[test]
fn of_two_that_take_the_same_rule_in_at_once_one_makes_the_program_and_both_name_it() {
    for round in 0..20 {
        let node = Node::new();
        let tables = [&SHAPES[..], &[journal::SHAPE, journal::SUBJECT_SHAPE]].concat();
        let writers = [1, 2].map(|fresh| {
            // A store of its own, so that nothing but the file keeps the two apart.
            let store = Store::open(&node.folder.file()).unwrap();
            (fresh, store.writer(&tables).unwrap())
        });
        let (identity, by) = (MADE.identity(), node.by());
        let files = (MADE.vectors, MADE.card);
        let rule = LibraryRule::from_parts(MADE.bundle_id, MADE.cxf, files, &identity).unwrap();
        let together = Barrier::new(writers.len());
        // Nothing in a thread may panic before the barrier: the other would wait for it for ever.
        let programs = thread::scope(|scope| {
            let taking = writers.map(|(fresh, mut writer)| {
                let (rule, by, together) = (&rule, &by, &together);
                scope.spawn(move || {
                    together.wait();
                    writer.change(|change| take_in(change, rule, id(fresh), by))
                })
            });
            taking.map(|thread| thread.join().unwrap().unwrap())
        });
        assert_eq!(programs[0], programs[1], "round {round}");
        assert!([id(1), id(2)].contains(&programs[0]));
        assert_eq!((node.rows(), node.entries().len()), ([1, 1, 1, 2], 1));
    }
}
