//! Bytes that nobody wrote as a configuration.

use std::fmt::Write as _;

use kelva_base::id::kind::{Device, Point};
use kelva_node::configuration::{MAX_BYTES, MAX_FINDINGS, MAX_POINTS, Refused, check};

use crate::fixture::{
    accepted, assert_found, assert_found_at, edit, good, id, line_of, name_of, place_of, refused,
};
use crate::made_up_zones::none;

fn refused_bytes(file: &[u8]) -> Refused {
    check(file, &none()).err().unwrap()
}

/// The one finding on bytes that are not looked into.
fn assert_unread(file: &[u8], line: usize, name: &str) {
    let refused = refused_bytes(file);
    let [finding] = refused.findings.as_slice() else {
        panic!("{refused}");
    };
    let place = place_of(finding);
    assert_eq!((place.line, &*place.key), (line, ""));
    assert_eq!(name_of(&finding.problem), name);
}

#[test]
fn a_file_may_be_as_long_as_the_limit_and_no_longer() {
    let fill = |length: usize| {
        let text = good();
        let rest = length - text.len() - 1;
        format!("{text}#{}", "x".repeat(rest))
    };
    assert_eq!(fill(MAX_BYTES).len(), MAX_BYTES);
    accepted(&fill(MAX_BYTES));
    assert_unread(fill(MAX_BYTES + 1).as_bytes(), 1, "TooLarge");
    assert_unread(&vec![0xFF; 50 * MAX_BYTES], 1, "TooLarge");
}

#[test]
fn bytes_that_are_not_utf8_are_refused_with_their_line() {
    let mut file = good().into_bytes();
    let at = good().find("Supply fan status").unwrap();
    let line = line_of(&good(), "Supply fan status");
    // Latin-1, as an old editor writes it.
    file[at] = 0xE9;
    assert_unread(&file, line, "NotUtf8");
    assert_unread(&[0xFF, 0xFE, b'a', 0], 1, "NotUtf8");
    assert_unread(b"a = 1\n\xC3", 2, "NotUtf8");
}

#[test]
fn a_byte_order_mark_is_refused() {
    assert_unread(format!("\u{FEFF}{}", good()).as_bytes(), 1, "ByteOrderMark");
    let utf16: Vec<u8> = "\u{FEFF}a = 1"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_unread(&utf16, 1, "NotUtf8");
}

/// The parser has a limit for brackets and one for dots. With many of both, its result is so deep that
/// dropping it overflows the stack, which ends the process and is no panic.
#[test]
fn text_that_is_nested_too_deep_is_refused_before_it_is_parsed() {
    let keys = vec!["k"; 79].join(".");
    let tables = format!("{}1{}", format!("{{{keys}=").repeat(79), "}".repeat(79));
    for (text, line) in [
        (format!("a = {tables}"), 1),
        (format!("a = 1\nb = {}", "[".repeat(100_000)), 2),
        (format!("a = {}", "{a=".repeat(40_000)), 1),
        (format!("{} = 1", vec!["a"; 60_000].join(".")), 1),
        (format!("[{}]", vec!["a"; 60_000].join(".")), 1),
        (format!("{}a", "[[".repeat(60_000)), 1),
    ] {
        assert_unread(text.as_bytes(), line, "TooDeep");
    }
}

/// A bracket that closes nothing takes the count of the depth back, and the parser goes on behind it.
#[test]
fn brackets_that_close_nothing_do_not_hide_the_depth_from_the_check() {
    for open in [
        "{k.k.k.k.k.k.k.k=]",
        "[}",
        "{k.k.k.k.k.k.k.k=[}",
        "{k.k.k.k.k.k.k.k=]}{",
    ] {
        for begin in ["", "a = ", "[a]\nb = "] {
            let text = format!("{begin}{}", open.repeat((MAX_BYTES - 10) / open.len()));
            let refused = refused_bytes(text.as_bytes());
            let name = name_of(&refused.findings[0].problem);
            assert!(name == "NotToml" || name == "TooDeep", "{name}");
        }
    }
}

#[test]
fn text_that_is_not_toml_is_refused_with_a_line_for_each_mistake() {
    for (old, new, line) in [
        ("port = 47808", "port 47808", "port 47808"),
        (
            "name = \"Operating mode\"",
            "name = \"Operating mode",
            "name = \"Operating mode",
        ),
        ("[store]", "[store", "[store\n"),
        ("confirmed = true", "confirmed = yes", "confirmed = yes"),
        ("2026-12-19T14:30:00Z", "2026-02-30T14:30:00Z", "2026-02-30"),
        ("2026-12-19T14:30:00Z", "2026-12-19T25:30:00Z", "T25:30"),
        // A key that is there twice.
        ("port = 47808", "port = 47808\nport = 47809", "port = 47809"),
    ] {
        let text = edit(&good(), old, new);
        let refused = refused(&text);
        let first = &refused.findings[0];
        assert_eq!(place_of(first).line, line_of(&text, line), "{refused}");
        assert!(
            refused
                .findings
                .iter()
                .all(|it| name_of(&it.problem) == "NotToml"),
            "{refused}"
        );
    }
    let text = edit(&good(), "port = 47808", "port 47808");
    let text = edit(&text, "[api]\naddress =", "[api]\naddress");
    assert_found(
        &text,
        &[
            ("port 47808", "", "NotToml"),
            ("address \"127", "", "NotToml"),
        ],
    );
}

/// A person who forgets the second bracket has made one mistake, however many keys are there twice.
#[test]
fn a_list_written_as_one_table_several_times_is_one_finding_that_says_how_to_write_it() {
    let all = good().replace("[[points]]", "[points]");
    let first = edit(&good(), "[[points]] # command", "[points] # command");
    let inputs = good().replace("[[rule.inputs]]", "[rule.inputs]");
    let store = edit(&good(), "[api]", "[store] # again\n[api]");
    for (text, at, name) in [
        (store, "# again", "[[store]]"),
        (all, "[points] # status", "[[points]]"),
        (first, "[[points]] # status", "[[points]]"),
        (inputs, "[rule.inputs] # of status", "[[rule.inputs]]"),
    ] {
        assert_found(&text, &[(at, "", "TableTwice")]);
        assert!(refused(&text).to_string().contains(name));
    }
    // A value in brackets is not the name of a table.
    let text = good() + "list = [\n[{ a = 1, a = \"horse\" }]\n]\n";
    let refused = refused(&text);
    assert_eq!(name_of(&refused.findings[0].problem), "NotToml");
    assert!(!refused.to_string().contains("horse"), "{refused}");
}

#[test]
fn the_findings_have_a_limit_and_the_others_are_counted() {
    let mut text = String::new();
    for number in 0..5_000 {
        writeln!(text, "key_{number} = {number}").unwrap();
    }
    let refused = refused_bytes(text.as_bytes());
    assert_eq!(refused.findings.len(), MAX_FINDINGS);
    // The eight sections are missing as well.
    assert_eq!(refused.findings.len() + refused.more, 5_008);
    let last = "5008 findings, of which 100 are shown";
    assert!(refused.to_string().ends_with(last), "{refused}");

    let refused = refused_bytes("=\n".repeat(MAX_BYTES / 2).as_bytes());
    assert_eq!(refused.findings.len(), MAX_FINDINGS);
}

/// The good file with more points, `count` in all.
fn with_points(count: usize) -> String {
    let mut text = good();
    for number in (7_u16..).take(count - 6) {
        write!(
            text,
            r#"
[[points]]
id = "{}"
name = "Temperature {number} of the equipment, in degrees"
device = "{}"
object_type = "analog-input"
object_instance = {number}
property = "present-value"
kind = "number"
unit = "DEG_C"
scale = "absolute"
range = [-40.0, 120.0]
stale_after_seconds = 60
"#,
            id::<Point>(number),
            id::<Device>(1),
        )
        .unwrap();
    }
    text
}

#[test]
fn a_list_has_a_limit_and_a_file_with_the_most_points_fits() {
    let text = with_points(MAX_POINTS);
    assert!(text.len() < MAX_BYTES * 2 / 3, "{}", text.len());
    assert_eq!(accepted(&text).site().points().len(), MAX_POINTS);
    let text = with_points(MAX_POINTS + 1);
    assert_found(&text, &[("[[points]] # command", "points", "TooMany")]);

    let entries = format!("\"{}\",", id::<Point>(1)).repeat(MAX_POINTS + 1);
    let text = edit(&good(), "points = [\n", &format!("points = [\n{entries}\n"));
    assert_found(&text, &[("points = [", "allow_list.points", "TooMany")]);
}

#[test]
fn values_that_are_huge_or_odd_are_findings_and_no_panic() {
    let digits = "9".repeat(50_000);
    for (value, name) in [
        (digits.as_str(), "OutOfRange"),
        (&format!("0x{}", "F".repeat(50_000)), "OutOfRange"),
        (&format!("{digits}.0"), "WrongType"),
        ("1e99999999999", "WrongType"),
        (&format!("\"{digits}\""), "WrongType"),
        ("9999-12-31T23:59:60+23:59", "WrongType"),
        ("0000-01-01", "WrongType"),
        ("[]", "WrongType"),
        ("{}", "WrongType"),
    ] {
        let text = edit(&good(), "port = 47808", &format!("port = {value}"));
        let line = line_of(&text, "port = ");
        assert_found_at(&text, &[(line, "network.port", name)]);
    }
    let text = edit(
        &good(),
        "range = [0.0, 100.0]",
        &format!("range = [0.0, {digits}.0]"),
    );
    let key = "points[3].range[1]";
    assert_found(&text, &[("range = [0.0", key, "OutOfRange")]);
}

#[test]
fn a_long_key_is_cut() {
    let text = format!("{} = 1\n", "k".repeat(100_000));
    let refused = refused(&text);
    assert!(refused.to_string().len() < 1_000, "{refused}");
}
