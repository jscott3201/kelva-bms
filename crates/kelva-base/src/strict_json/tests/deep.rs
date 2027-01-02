//! How deep a text may go, in a thread with as much stack as a thread has that nobody gave more.

use super::*;

/// Runs `check` in a thread of 2 MiB. Without room for the reader the process ends, and the test with it.
fn with_the_stack_of_a_thread(check: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(2 * 1024 * 1024);
    thread.spawn(check).unwrap().join().unwrap();
}

/// What goes `levels` deep, each level on a line of its own: objects, lists in the one object, both by turns, and objects
/// in the second value of a key that is there twice.
fn shapes(levels: usize) -> [String; 4] {
    let (object, list) = (("\n{\"a\":", "}"), ("\n[", "]"));
    let text = |first: &str, by_turns: &[(&str, &str)]| {
        let inside = || (1..levels).map(|level| by_turns[level % by_turns.len()]);
        let opened: String = inside().map(|(open, _)| open).collect();
        let closed: String = inside().rev().map(|(_, close)| close).collect();
        format!("{{{first}\"a\":{opened}1{closed}}}")
    };
    [
        text("", &[object]),
        text("", &[list]),
        text("", &[object, list]),
        text("\"a\":0,", &[object]),
    ]
}

fn told(text: &str, levels: u8) -> Option<(usize, MistakeKind)> {
    let bytes = text.len();
    let read = read(
        text.as_bytes(),
        Bounds {
            bytes,
            levels,
            repeated_keys: 1,
        },
    );
    // The tree is freed here too, in the same thread.
    read.err().map(|it| (it.line, it.kind))
}

#[test]
fn the_last_level_within_the_bound_is_read_and_freed_and_the_next_one_refused_on_its_line() {
    with_the_stack_of_a_thread(|| {
        for bound in [1, 2, 8, 9, 254, 255] {
            let levels = usize::from(bound);
            for (fits, too_deep) in shapes(levels).iter().zip(shapes(levels + 1)) {
                assert_eq!(told(fits, bound), None, "{bound} levels of {fits}");
                assert_eq!(
                    told(&too_deep, bound),
                    Some((levels + 1, TooDeep)),
                    "{too_deep}"
                );
            }
        }
    });
}

#[test]
fn a_bound_of_no_level_takes_no_object() {
    assert_eq!(told("{}", 0), Some((1, TooDeep)));
    assert_eq!(told("\n{\"a\":1,}", 0), Some((2, TooDeep)));
    assert_eq!(told("[]", 0), Some((1, NotAnObject)));
}

#[test]
fn a_text_that_goes_deeper_than_any_stack_is_refused_at_the_bound() {
    with_the_stack_of_a_thread(|| {
        let unclosed = format!("{{\"a\":{}", "\n[".repeat(200_000));
        for bound in [1, 8, 255] {
            let expected = Some((usize::from(bound) + 1, TooDeep));
            for text in shapes(60_000) {
                assert_eq!(told(&text, bound), expected);
            }
            assert_eq!(told(&unclosed, bound), expected);
        }
    });
}
