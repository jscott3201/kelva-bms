//! Every text that is refused, with the line and the kind of its first mistake.

use super::*;

/// What stands in the outermost object. A row begins with its kind, and ` | ` stands between two texts. Four bytes from the
/// `\u123é` on end inside its last letter.
const INSIDE: &str = r##"
Comment | // c | /* c */ | # c | "a" // c | "a" /* c */: 1 | "a" # c | "a": // c | "a": /* c */ 1 | "a": # c
Comment | "a":1 // c | "a":1 /* c */ | "a":1# c | "a":1, // c | "a":1, # c | "a":[// c | "a":[1 /* c */] | "a":[1, # c
CommaAfterTheLast | "a":1, | "a":1 , | "a":[1,] | "a":[1 , ] | "a":[{},] | "a":{"b":1,} | "a":[1,}
CommaMissing | "a":1 "b":2 | "a":[1 2] | "a":[1} | "a":1] | "a":1:2 | "a":truex | "a":"b"c | "a":1 / | "a":[[][]]
ColonMissing | "a" 1 | "a" | "a", "b":1 | "a"=1 | "a"{} | "a":{"b"}
KeyIsNoText | a: 1 | 'a': 1 | 1: 1 | , | "a":1,,"b":2 | null: 1 | [] | "a":{b:1} | "a":1, /
NumberForm | "a":007 | "a":00 | "a":-01 | "a":0x1f | "a":1_000 | "a":1. | "a":1.e5 | "a":1e | "a":1e+ | "a":-
NumberForm | "a":-a | "a":--1 | "a":1.5.2 | "a":1e5.2 | "a":1-2 | "a":1+ | "a":2026-12-19 | "a":[1.] | "a":12h
NoValue | "a":'a' | "a":nan | "a":NaN | "a":+1 | "a":.5 | "a":True | "a":truth | "a":nul | "a":fals | "a":b
NoValue | "a": | "a":[,1] | "a":[1,,2] | "a"::1 | "a":, "b":1 | "a":[} | "a":]
UnknownEscape | "a":"\x" | "a":"\U0041" | "a":"\u12g4" | "a":"\u+123" | "a":"\u12é4" | "a":"\u" | "a":"\'" | "a":"\é"
UnknownEscape | "\x":1 | "\u12g4":1 | "\u123é":1 | "a":"\u123é" | "a":"\u1€" | "a":"\ud83d\u12g4" | "a":["\0"]
HalfOfAPair | "a":"\ud800" | "a":"\udc00" | "a":"\ud800A" | "a":"\ud800\u0041" | "a":"\ud800\ud800" | "a":"\udbff\n"
HalfOfAPair | "\ud800":1 | "\udc00":1 | "\ud800A":1 | "\ud800\u0041":1 | "\ud800\ud800":1 | "a":"b\udfffc"
"##;

/// Once on the first line and once on the fourth, behind line ends of each form and a `\r` alone, which ends no line.
#[test]
fn each_mistake_of_syntax_is_told_with_its_kind_and_its_line() {
    let check = |inside: &str, kind: &str| {
        for (before, line) in [("", 1), ("\r\n\"x\":1,\r\"y\":[2,\r\n3],\n", 4)] {
            let text = format!("{{{before}{inside}}}");
            let (found, as_kind) = mistake(&text);
            assert_eq!((found, &*format!("{as_kind:?}")), (line, kind), "{text}");
        }
    };
    for row in INSIDE.lines().filter(|row| !row.is_empty()) {
        let mut cells = row.split(" | ");
        let kind = cells.next().unwrap();
        cells.for_each(|inside| check(inside, kind));
    }
    for control in '\0'..' ' {
        check(&format!("\"a\":\"b{control}c\""), "ControlInText");
        check(&format!("\"a{control}\":1"), "ControlInText");
    }
    for (inside, kind) in [
        ("\u{feff}\"a\":1", "KeyIsNoText"),
        ("\"a\"\u{feff}:1", "ColonMissing"),
        ("\"a\":\u{feff}1", "NoValue"),
        ("\"a\":1\u{feff}", "CommaMissing"),
        ("\"a\":\u{a0}1", "NoValue"),
        ("\"a\":1\u{c}", "CommaMissing"),
    ] {
        check(inside, kind);
    }
}

#[test]
fn a_mistake_has_the_line_of_its_own_place_and_not_of_what_shows_it() {
    for (text, line, kind) in [
        ("{\"a\":1,\n\n}", 1, CommaAfterTheLast),
        ("{\"a\":[1\n,\r\n]}", 2, CommaAfterTheLast),
        ("{\"a\":1,\n# c\n}", 2, Comment),
        ("{\"a\":1\n\n\"b\":2}", 3, CommaMissing),
        ("{\"a\"\n1}", 2, ColonMissing),
        ("{\"a\":\n}", 2, NoValue),
        ("{\"a\":\"b\nc\"}", 1, ControlInText),
    ] {
        assert_eq!(mistake(text), (line, kind), "{text}");
    }
}

#[test]
fn a_text_that_is_not_one_object_says_what_it_is() {
    for (text, line, kind) in [
        (&b""[..], 1, Empty),
        (b" \t\r\n\n ", 1, Empty),
        (b"// c\n{}", 1, Comment),
        (b"\n\n/* c */{}", 3, Comment),
        (b"# c\n[site]", 1, NotAnObject),
        (b"\n[]", 2, NotAnObject),
        (b"7", 1, NotAnObject),
        (b"\"a\"", 1, NotAnObject),
        (b"/ {}", 1, NotAnObject),
        (b"}", 1, NotAnObject),
        (b"\n\0{}", 2, NotAnObject),
        (b"\x0c{}", 1, NotAnObject),
        (b"\x0b{}", 1, NotAnObject),
        (b"\xc2\xa0{}", 1, NotAnObject),
        (b"\xe2\x80\xa8{}", 1, NotAnObject),
        (b"\xc3", 1, NotAnObject),
        (b"\n\xf0\x9f", 2, NotAnObject),
        (b"\xef\xbb", 1, NotAnObject),
        (b"\xef\xbb\xbf{}", 1, ByteOrderMark),
        (b"\xef\xbb\xbf\xef\xbb\xbf{}", 1, ByteOrderMark),
        (b"\xef\xbb\xbf", 1, ByteOrderMark),
        (b"\n\xef\xbb\xbf{}", 2, NotAnObject),
        (b"{}\n{}", 2, BehindTheObject),
        (b"{},", 1, BehindTheObject),
        (b"{}}", 1, BehindTheObject),
        (b"{}\n\0", 2, BehindTheObject),
        (b"{}\x0c", 1, BehindTheObject),
        (b"{}\xc2\xa0", 1, BehindTheObject),
        (b"{}\r\n\xef\xbb\xbf", 2, BehindTheObject),
        (b"{}/", 1, BehindTheObject),
        (b"{\n}\n// c", 3, Comment),
        (b"{}/* c */", 1, Comment),
        (b"{}\n\n# c", 3, Comment),
    ] {
        assert_eq!(
            mistake(text),
            (line, kind),
            "{:?}",
            text.escape_ascii().to_string()
        );
    }
}

#[test]
fn a_byte_that_is_no_utf8_is_told_with_its_line_before_any_mistake_of_syntax() {
    for (text, line) in [
        (&b"{\"a\xff\":1}"[..], 1),
        (b"{\n\"a\":\"\xff\"}", 2),
        (b"{}\n\n\xff", 3),
        (b"{\"a\":1,}\n\xff", 2),
        (b"\xef\xbb\xbf{\n\xff}", 2),
        (b"[\n\xff", 2),
        (b"{\"a\":\"\xed\xa0\x80\"}", 1),
        (b"{\"a\":\"\xc0\xaf\"}", 1),
        (b"{\"a\":\"\xe0\x80\xaf\"}", 1),
        (b"{\"a\":\"\xf4\x90\x80\x80\"}", 1),
        (b"{\"a\":\"\xc3\n\"}", 1),
        (b"{\"a\":\"\xed\xa0", 1),
        (b"\xff\xfe{\0}\0", 1),
        (b"\xfe\xff\0{\0}", 1),
    ] {
        assert_eq!(
            mistake(text),
            (line, NotUtf8),
            "{:?}",
            text.escape_ascii().to_string()
        );
    }
}

#[test]
fn a_character_that_is_cut_off_at_the_end_is_an_early_end_and_hides_no_mistake_before_it() {
    for character in ["é", "€", "😀"] {
        for cut in 1..character.len() {
            for (before, line, kind) in [
                ("{\n\"a\":\"", 2, EndsEarly),
                ("{\n\"a", 2, EndsEarly),
                ("{\n\"a\":\"\\", 2, EndsEarly),
                ("{\n\"a\":", 2, EndsEarly),
                ("{\n\"a\":1", 2, EndsEarly),
                ("{\n", 2, EndsEarly),
                ("{\"a\":1,}\n", 1, CommaAfterTheLast),
                ("{}\n", 2, BehindTheObject),
            ] {
                let text = [before.as_bytes(), &character.as_bytes()[..cut]].concat();
                assert_eq!(
                    mistake(&text),
                    (line, kind),
                    "{before} and {cut} of {character}"
                );
            }
        }
    }
}

/// A file as a person writes one, with everything in it that can be cut in two.
const SAMPLE: &str = "{\r\n  \"note\": \"Plant room, 2\u{20ac} \u{1f600} \\\"north\\\" \\u00e9\\ud83d\\ude00\",\r\n  \
    \"port\": 47808, \"low\": -12.5e+3,\n  \"on\": true, \"off\": false, \"none\": null,\n  \
    \"points\": [\n    { \"id\": \"a\\u002f1\", \"every\": 0 },\n    { \"\": [], \"b\": {} }\n  ]\n}\r\n \t\n";

#[test]
fn a_file_that_is_cut_off_after_any_of_its_bytes_ends_early_but_for_the_line_ends_behind_it() {
    let closed = SAMPLE.rfind('}').unwrap() + 1;
    for cut in 1..closed {
        let text = &SAMPLE.as_bytes()[..cut];
        let line = 1 + text.iter().filter(|byte| **byte == b'\n').count();
        assert_eq!(
            mistake(text),
            (line, EndsEarly),
            "{:?}",
            text.escape_ascii().to_string()
        );
    }
    let whole = outline_of(&object(SAMPLE));
    for cut in closed..SAMPLE.len() {
        assert_eq!(outline_of(&object(&SAMPLE[..cut])), whole);
    }
}

#[test]
fn a_text_of_the_longest_size_is_taken_and_one_byte_more_is_not_looked_into() {
    let bounds = |bytes| Bounds { bytes, ..NODE_FILE };
    let text = b"{\"a\": 1}\n";
    assert!(read(text, bounds(text.len())).is_ok());
    for (text, most) in [
        (&text[..], text.len() - 1),
        (&b"{}"[..], 0),
        (&[b'\n', 0xff, 0xff], 1),
    ] {
        let mistake = read(text, bounds(most)).unwrap_err();
        assert_eq!((mistake.line, mistake.kind), (1, TooLong));
    }
}

#[test]
fn of_a_mistake_of_syntax_and_a_level_past_the_bound_the_first_in_the_text_is_told() {
    let deep = "[\n".repeat(9);
    assert_eq!(
        mistake(format!("{{\"a\":1 \"b\":{deep}")),
        (1, CommaMissing)
    );
    assert_eq!(
        mistake(format!("{{\"a\":{deep} 1 2, \"b\" ]")),
        (8, TooDeep)
    );
    assert_eq!(
        mistake("{\"a\":1,\n\"a\":2,\n\"b\" 3}"),
        (3, ColonMissing),
        "and no key twice"
    );
}
