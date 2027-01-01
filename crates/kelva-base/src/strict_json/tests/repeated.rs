//! A key that is there twice is never passed over, and the tree has its first value.

use super::*;

/// Each text with the bound of the list, the keys that are told, each with its line, and how many are only counted.
#[test]
fn each_key_that_comes_again_is_told_with_its_line_or_counted() {
    for (text, bound, told, not_told) in [
        ("{\"a\":1,\n\"b\":2}", 9, &[][..], 0),
        ("{\"a\":1,\n\"a\":2}", 9, &[(2, "a")], 0),
        ("{\"a\":1,\n\"a\"\n:\n1}", 9, &[(2, "a")], 0),
        (
            "{\"a\":1,\n\"b\":2,\n\"a\":3,\n\"a\":4}",
            9,
            &[(3, "a"), (4, "a")],
            0,
        ),
        ("{\"o\":{\"a\":1,\n\"a\":2}}", 9, &[(2, "a")], 0),
        ("{\"l\":[1,[{\"a\":1,\n\"a\":2}]]}", 9, &[(2, "a")], 0),
        ("{\"a/\":1,\n\"\\u0061\\/\":2}", 9, &[(2, "a/")], 0),
        ("{\"\":1,\n\"\":2}", 9, &[(2, "")], 0),
        ("{\"l\":[{\"a\":1},{\"a\":2}],\"a\":{\"a\":3}}", 9, &[], 0),
        (
            "{\"a\":1,\"A\":2,\"a \":3,\"\\u00e9\":4,\"e\\u0301\":5}",
            9,
            &[],
            0,
        ),
        // The key itself before those in its value, and its value is read like any other.
        (
            "{\"a\":1,\n\"a\":{\"b\":1,\n\"b\":[{\"c\":1,\n\"c\":2}]},\n\"d\":1,\"d\":2}",
            9,
            &[(2, "a"), (3, "b"), (4, "c"), (5, "d")],
            0,
        ),
        ("{\"a\":1,\n\"a\":2,\n\"a\":3}", 2, &[(2, "a"), (3, "a")], 0),
        (
            "{\"a\":1,\n\"a\":2,\n\"a\":3,\n\"a\":4}",
            2,
            &[(2, "a"), (3, "a")],
            1,
        ),
        ("{\"a\":1,\n\"b\":2,\n\"b\":3,\n\"a\":4}", 0, &[], 2),
    ] {
        let bounds = Bounds {
            repeated_keys: bound,
            ..NODE_FILE
        };
        let (_, repeated) = read(text.as_bytes(), bounds).unwrap().with_repeated_keys();
        let found: Vec<_> = repeated
            .told
            .iter()
            .map(|it| (it.line, it.key.as_str()))
            .collect();
        assert_eq!((&found[..], repeated.not_told), (told, not_told), "{text}");
    }
}

#[test]
fn whoever_refuses_a_key_that_comes_again_gets_the_first_one_whatever_the_bound() {
    let text = b"{\"a\":1,\n\"b\":{\"c\":1,\n\"c\":2},\n\"a\":3}";
    for repeated_keys in [0, 1, 9] {
        let bounds = Bounds {
            repeated_keys,
            ..NODE_FILE
        };
        let first = read(text, bounds)
            .unwrap()
            .refusing_repeated_keys()
            .unwrap_err();
        assert_eq!((first.line, first.key.as_str()), (3, "c"));
    }
}

#[test]
fn the_tree_has_the_first_value_of_a_key_that_comes_again_and_both_ways_tell_of_it() {
    let text = b"{\"a\":\"first\",\"b\":[{\"c\":1,\"c\":2}],\"a\":\"later\",\"d\":null}";
    let document = || read(text, NODE_FILE).unwrap();
    let (object, repeated) = document().with_repeated_keys();
    assert_eq!(
        outline_of(&object),
        r#"{"a": "first", "b": [{"c": 1}], "d": null}"#
    );
    assert_eq!((repeated.told.len(), repeated.not_told), (2, 0));
    assert_eq!(
        document().refusing_repeated_keys().unwrap_err(),
        repeated.told[0]
    );
}

/// The reader goes on in a value that it drops: its syntax and its depth count.
#[test]
fn the_value_of_a_key_that_comes_again_is_read_as_strictly_as_the_first() {
    let deep = "[".repeat(8);
    for (value, kind) in [
        ("[1,]", CommaAfterTheLast),
        ("007", NumberForm),
        (&deep, TooDeep),
    ] {
        assert_eq!(mistake(format!("{{\"a\":1,\n\"a\":{value}}}")), (2, kind));
    }
}
