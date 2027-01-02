//! What a section may not say by itself: the first pass.

use crate::fixture::{
    accepted, assert_found, assert_found_at, edit, good, id, line_of, refused, set, set_in,
};
use crate::made_up_zones::none;
use kelva_base::id::kind::{Device, Equipment, Point};

/// Asserts that one finding, at its own line, is all that is wrong when `line` is in the table that comes
/// after `table`. `path` is that of the table.
#[track_caller]
fn assert_refuses(table: &str, path: &str, line: &str, name: &str) {
    let (key, _) = line.split_once(" = ").unwrap();
    let path = format!("{path}.{key}");
    assert_found(&set(table, key, line), &[(line, &path, name)]);
}

/// Every line of the good file that the node can do without. All the others are needed.
const DISPENSABLE: [&str; 4] = [
    "time_zone = ",
    "device_fault = ",
    "out_of_service = ",
    "commands_per_minute = ",
];

#[test]
fn a_file_without_any_one_of_its_lines_is_refused() {
    let text = good();
    let lines: Vec<&str> = text.lines().collect();
    for (at, line) in lines.iter().enumerate() {
        let is_dispensable = line.is_empty()
            || line.starts_with('#')
            // An entry of the list of points that may be commanded.
            || line.starts_with("  \"")
            || DISPENSABLE.iter().any(|key| line.starts_with(key));
        let mut rest = lines.clone();
        rest.remove(at);
        let rest = rest.join("\n");
        let result = kelva_node::configuration::check(rest.as_bytes(), &none());
        if line.starts_with("device_fault = ") {
            // It leaves its reason behind.
            assert_eq!(result.unwrap_err().findings.len(), 1);
        } else {
            assert_eq!(result.is_ok(), is_dispensable, "without {line:?}");
        }
    }
}

#[test]
fn a_missing_field_is_named_with_the_line_of_its_table() {
    for (table, path, keys) in [
        ("[network]", "network", "id interface port broadcast"),
        ("[device]", "device", "id instance address"),
        (
            "[[points]] # damper",
            "points[3]",
            "name device object_type object_instance property unit range stale_after_seconds",
        ),
        ("[[points]] # mode", "points[4]", "id range"),
        ("[rule]", "rule", "library_id program_key equipment"),
        (
            "[[rule.inputs]] # of status",
            "rule.inputs[1]",
            "input point",
        ),
        ("[level_table]", "level_table", "confirmed"),
        (
            "[level_table.priorities]",
            "level_table.priorities",
            "emergency operator demand agent request sequence schedule",
        ),
        ("[store]", "store", "path"),
        ("[api]", "api", "address"),
    ] {
        for key in keys.split(' ') {
            let path = format!("{path}.{key}");
            assert_found(&set(table, key, ""), &[(table, &path, "Missing")]);
        }
    }
    // These are needed for what another field says.
    for (table, path, key) in [
        ("[[points]] # temperature", "points[2]", "scale"),
        (
            "[[rule.inputs]] # of command",
            "rule.inputs[0]",
            "device_fault_reason",
        ),
        ("[level_table]", "level_table", "confirmed_by"),
        ("[level_table]", "level_table", "confirmed_at"),
    ] {
        let path = format!("{path}.{key}");
        assert_found(&set(table, key, ""), &[(table, &path, "NeededBy")]);
    }
}

#[test]
fn a_missing_kind_is_the_one_finding_and_its_unit_and_range_are_no_unknown_keys() {
    let text = set("# temperature", "kind", "");
    assert_found(&text, &[("# temperature", "points[2].kind", "Missing")]);
}

#[test]
fn every_section_is_needed() {
    let missing = [
        "network",
        "device",
        "points",
        "rule",
        "level_table",
        "allow_list",
        "store",
        "api",
    ]
    .map(|section| (1, section, "Missing"));
    assert_found_at("", &missing);
    assert_found_at("# nothing\n", &missing);
}

#[test]
fn a_key_that_the_node_does_not_know_is_refused_wherever_it_is() {
    for (table, path) in [
        ("[site]", "site"),
        ("[network]", "network"),
        ("[device]", "device"),
        ("[[points]] # mode", "points[4]"),
        ("[rule]", "rule"),
        ("[[rule.inputs]] # of status", "rule.inputs[1]"),
        ("[level_table]", "level_table"),
        ("[level_table.priorities]", "level_table.priorities"),
        ("[allow_list]", "allow_list"),
        ("[store]", "store"),
        ("[api]", "api"),
    ] {
        let text = edit(&good(), table, &format!("{table}\nextra = 1 #"));
        let path = format!("{path}.extra");
        assert_found(&text, &[("extra", &path, "UnknownKey")]);
    }
    let text = edit(&good(), "# A supply fan.", "extra = 1");
    assert_found(&text, &[("extra", "extra", "UnknownKey")]);
    let text = format!("{}[extra]\na = 1\nb = 2\n", good());
    assert_found(&text, &[("[extra]", "extra", "UnknownKey")]);
    // Another case is another key.
    let text = set("[api]", "address", "Address = \"127.0.0.1:8080\"");
    let missing = ("[api]", "api.address", "Missing");
    assert_found(&text, &[missing, ("Address", "api.Address", "UnknownKey")]);
}

#[test]
fn no_finding_repeats_the_value_of_a_key_that_the_node_does_not_know() {
    let secret = "\"correct horse battery staple\"";
    for line in [
        format!("password = {secret}"),
        format!("password = {{ value = {secret} }}"),
        format!("password = [{secret}]"),
    ] {
        let text = edit(&good(), "[network]\n", &format!("[network]\n{line}\n"));
        let refused = refused(&text);
        let shown = format!("{refused} {refused:?}");
        assert!(!shown.contains("horse"), "{shown}");
    }
    // The parser's own error shows the line with the mistake.
    for line in [
        "password = correct_horse_battery",
        "password = \"correct horse battery",
    ] {
        let text = edit(&good(), "[network]\n", &format!("[network]\n{line}\n"));
        let of_parser = toml::de::DeTable::parse(&text).unwrap_err().to_string();
        assert!(of_parser.contains("horse"), "{of_parser}");
        let refused = refused(&text);
        let shown = format!("{refused} {refused:?}").replace(['\n', '\r'], "");
        assert!(!shown.contains("horse"), "{shown}");
    }
}

/// Whoever confirmed the level table is a person. Neither a finding nor the parser's own mistake may say who.
#[test]
fn no_finding_repeats_the_name_of_whoever_confirmed_the_table() {
    let name = "Ada Lovelace";
    let long = name.repeat(30);
    let lines = [
        "confirmed_by = \"Ada Lovelace\\u0000\"".to_owned(),
        "confirmed_by = \"Ada Lovelace\\n\"".to_owned(),
        format!("confirmed_by = \"{long}\""),
        format!("confirmed_by = [\"{name}\"]"),
        format!("confirmed_by = {{ name = \"{name}\" }}"),
        format!("confirmed_by = \"{name}\"\nconfirmed_by = \"{name}\""),
        format!("confirmed_by = \"{name}\"\nconfirmed_in = \"{name}\""),
        format!("confirmed_by = \"{name}"),
        format!("confirmed_by = {name}"),
        format!("confirmed_by \"{name}\""),
        format!("confirmed_by = \"\\q{name}\""),
        format!("confirmed_by = \"{name}\" {name}"),
    ];
    let broken = lines.map(|line| set("[level_table]", "confirmed_by", &line));
    let unconfirmed = set("[level_table]", "confirmed", "confirmed = false");
    let unconfirmed = edit(&unconfirmed, "A. Person", name);
    for text in broken.into_iter().chain([unconfirmed]) {
        let refused = refused(&text);
        let shown = format!("{refused} {refused:?} {refused:#?}");
        assert!(
            !shown.contains("Ada") && !shown.contains("Lovelace"),
            "{shown}"
        );
    }
}

/// The file with one entry of each list that is a number and no table. Nothing follows from what the entry
/// may have been.
#[test]
fn an_entry_that_is_no_table_is_one_finding() {
    let text = good();
    let (begin, end) = (
        text.find("[[points]]").unwrap(),
        text.find("[rule]").unwrap(),
    );
    let text = format!("points = [1]\n{}{}", &text[..begin], &text[end..]);
    assert_found(&text, &[("points = [1]", "points[0]", "WrongType")]);
    let text = good();
    let begin = text.find("[[rule.inputs]]").unwrap();
    let end = text.find("[level_table]").unwrap();
    let text = format!("{}inputs = [1]\n{}", &text[..begin], &text[end..]);
    assert_found(&text, &[("inputs = [1]", "rule.inputs[0]", "WrongType")]);
}

#[test]
fn a_value_of_another_type_is_refused_with_its_line() {
    for (table, path, line) in [
        ("[network]", "network", "id = 1"),
        ("[network]", "network", "port = \"47808\""),
        ("[network]", "network", "port = 47808.0"),
        ("[device]", "device", "instance = true"),
        ("# mode", "points[4]", "name = [\"Operating mode\"]"),
        ("# mode", "points[4]", "range = 1"),
        ("# mode", "points[4]", "kind = 4"),
        ("# mode", "points[4]", "stale_after_seconds = 60.5"),
        ("# damper", "points[3]", "range = { lowest = 0 }"),
        ("[level_table]", "level_table", "confirmed = \"true\""),
        ("[level_table]", "level_table", "confirmed = 1"),
        (
            "[level_table]",
            "level_table",
            "confirmed_at = \"2026-12-19T14:30:00Z\"",
        ),
        ("[level_table.", "level_table.priorities", "agent = \"12\""),
        ("[store]", "store", "path = {}"),
    ] {
        assert_refuses(table, path, line, "WrongType");
    }
    // An entry of a list, and a section.
    let text = set("# damper", "range", "range = [0.0, \"100\"]");
    assert_found(
        &text,
        &[("range = [0.0", "points[3].range[1]", "WrongType")],
    );
    let text = edit(&good(), "[store]\npath =", "[[store]]\npath =");
    assert_found(&text, &[("[[store]]", "store", "WrongType")]);
}

#[test]
fn a_number_outside_its_range_is_refused() {
    for (table, path, key, values) in [
        (
            "[network]",
            "network",
            "port",
            "0 65536 -1 99999999999999999999",
        ),
        ("[device]", "device", "instance", "-1 4194303 0xFFFF_FFFF"),
        ("# mode", "points[4]", "object_instance", "-1 4194303"),
        ("# mode", "points[4]", "stale_after_seconds", "0 -14 901"),
        (
            "[level_table.",
            "level_table.priorities",
            "demand",
            "0 17 -7",
        ),
        ("[api]", "api", "commands_per_minute", "0 601 -30"),
    ] {
        for value in values.split(' ') {
            assert_refuses(table, path, &format!("{key} = {value}"), "OutOfRange");
        }
    }
    for (table, path, line) in [
        ("# damper", "points[3].range[0]", "range = [inf, 10.0]"),
        ("# damper", "points[3].range[0]", "range = [-inf, 10.0]"),
        ("# damper", "points[3].range[0]", "range = [nan, 10.0]"),
        ("# damper", "points[3].range[1]", "range = [1.0, 1e999]"),
        ("# mode", "points[4].range[0]", "range = [0, 4]"),
        ("# mode", "points[4].range[1]", "range = [1, 4294967296]"),
    ] {
        assert_found(&set(table, "range", line), &[(line, path, "OutOfRange")]);
    }
}

/// A site configuration holds whole numbers only up to there. Some controllers report the ends of a type of number as the
/// limits of a point that has none, and somebody can copy them.
#[test]
fn a_range_that_no_row_can_hold_is_refused_and_the_finding_says_what_to_write() {
    let range = |lowest: &str, highest: &str| {
        let line = format!("range = [{lowest}, {highest}]");
        (set("# damper", "range", &line), line)
    };
    let (text, line) = range("-3.4e38", "3.4e38");
    let [lowest, highest] = [0, 1].map(|end| format!("points[3].range[{end}]"));
    assert_found(
        &text,
        &[
            (&line, &lowest, "OutOfRange"),
            (&line, &highest, "OutOfRange"),
        ],
    );
    let says = refused(&text).findings[0].to_string();
    let line = line_of(&text, &line);
    assert_eq!(
        says,
        format!(
            "line {line}, {lowest}: expected a number from -9007199254740991 to 9007199254740991; write the lowest and \
             the highest value that the point can really have"
        )
    );
    accepted(&range("-9007199254740991", "9007199254740991.0").0);
    for (lowest, highest, key) in [
        ("-9007199254740992", "0", &*lowest),
        ("0.0", "9007199254740992.0", &*highest),
    ] {
        let (text, line) = range(lowest, highest);
        assert_found(&text, &[(&line, key, "OutOfRange")]);
    }
}

#[test]
fn a_range_is_two_numbers_that_rise() {
    for value in ["[]", "[1]", "[1, 2, 3]", "[2, 1]", "[2, 2]"] {
        for (table, path) in [("# mode", "points[4]"), ("# damper", "points[3]")] {
            assert_refuses(table, path, &format!("range = {value}"), "NotARange");
        }
    }
}

#[test]
fn an_id_of_another_kind_or_of_none_is_refused() {
    let point = id::<Point>(3).to_string();
    for wrong in [
        id::<Equipment>(3).to_string(),
        point.to_uppercase(),
        point.replace("pt_", ""),
        format!("{point} "),
        point[..28].to_owned(),
        String::new(),
    ] {
        let line = format!("id = \"{wrong}\"");
        assert_refuses("# temperature", "points[2]", &line, "NotAnId");
    }
    let wrong = id::<Device>(1);
    for (table, path, key) in [
        ("[network]", "network", "id"),
        ("[rule]", "rule", "equipment"),
        ("# of status", "rule.inputs[1]", "point"),
    ] {
        assert_refuses(table, path, &format!("{key} = \"{wrong}\""), "NotAnId");
    }
    let entry = format!("points = [\n  \"{wrong}\", # wrong\n");
    let text = edit(&good(), "points = [\n", &entry);
    assert_found(&text, &[("# wrong", "allow_list.points[0]", "NotAnId")]);
}

#[test]
fn an_address_that_is_not_one_station_is_refused() {
    for (table, path, key, values) in [
        // Every interface at once, a network, many stations, a mask, a port and a name.
        (
            "[network]",
            "network",
            "interface",
            "0.0.0.0 0.1.2.3 224.0.0.1 255.255.255.0 192.0.2.10:1 eth0",
        ),
        (
            "[network]",
            "network",
            "broadcast",
            "0.0.0.0 224.0.0.1 255.255.255.0 192.0.2.0/24",
        ),
        (
            "[device]",
            "device",
            "address",
            "192.0.2.20 192.0.2.20:0 192.0.2.20:65536 0.0.0.0:47808 255.255.255.255:47808 \
             224.0.0.1:47808 ahu-1.example:47808 [::1]:47808",
        ),
        (
            "[api]",
            "api",
            "address",
            "127.0.0.1 127.0.0.1:65536 localhost:8080 8080 :8080 http://127.0.0.1:8080",
        ),
    ] {
        for value in values.split(' ').chain([""]) {
            assert_refuses(table, path, &format!("{key} = \"{value}\""), "WrongForm");
        }
    }
    accepted(&set(
        "[network]",
        "broadcast",
        "broadcast = \"255.255.255.255\"",
    ));
}

#[test]
fn the_api_opens_on_no_address_that_another_machine_reaches() {
    for value in [
        "0.0.0.0:80",
        "192.0.2.10:80",
        "[::]:80",
        "[::ffff:127.0.0.1]:80",
    ] {
        let line = format!("address = \"{value}\"");
        assert_refuses("[api]", "api", &line, "NotLoopback");
    }
}

#[test]
fn a_store_is_one_file_at_an_absolute_path() {
    for value in [
        "",
        "node.db",
        "../node.db",
        "~/node.db",
        ":memory:",
        "file:/var/lib/kelva/node.db",
        "/",
        "/var/lib/kelva/",
        "/var/lib/kelva/.",
        "/var/lib/kelva/..",
        "/var/lib/no\\u0000de.db",
        "/var/lib/no\\nde.db",
    ] {
        assert_refuses(
            "[store]",
            "store",
            &format!("path = \"{value}\""),
            "WrongForm",
        );
    }
}

#[test]
fn a_text_that_people_cannot_read_is_refused() {
    let long = "n".repeat(257);
    for value in [
        "",
        " ",
        "...",
        "a\\tb",
        "a\\u202Eb",
        "a\\u0000",
        "\\uFEFFa",
        &long,
    ] {
        for (table, path, key) in [
            ("# mode", "points[4]", "name"),
            ("[level_table]", "level_table", "confirmed_by"),
            ("# of command", "rule.inputs[0]", "device_fault_reason"),
        ] {
            assert_refuses(table, path, &format!("{key} = \"{value}\""), "UnusableText");
        }
    }
    accepted(&set(
        "# mode",
        "name",
        &format!("name = \"{}\"", &long[..256]),
    ));
}

#[test]
fn a_word_that_the_field_does_not_take_is_refused_with_those_that_it_does() {
    for (table, path, line) in [
        ("# mode", "points[4]", "kind = \"Multistate\""),
        ("# mode", "points[4]", "object_type = \"multi-state\""),
        ("# mode", "points[4]", "property = \"status-flags\""),
        ("# temperature", "points[2]", "unit = \"NO_SUCH_UNIT\""),
        ("# temperature", "points[2]", "scale = \"relative\""),
        (
            "# of command",
            "rule.inputs[0]",
            "out_of_service = \"ignore\"",
        ),
        ("# of command", "rule.inputs[0]", "device_fault = \"Pass\""),
    ] {
        assert_refuses(table, path, line, "NotOneOf");
    }
    let refused = refused(&set("# mode", "property", "property = \"status-flags\""));
    let problem = refused.findings[0].problem.to_string();
    assert_eq!(problem, "\"status-flags\" is none of: present-value");
}

#[test]
fn a_kind_fits_the_type_of_its_object() {
    let text = set("# mode", "object_type", "object_type = \"binary-value\"");
    assert_found(
        &text,
        &[("kind = \"multi", "points[4].kind", "KindOfObject")],
    );
    let text = set("# note", "object_type", "object_type = \"analog-value\"");
    assert_found(
        &text,
        &[("kind = \"text\"", "points[5].kind", "KindOfObject")],
    );
}

/// The kind or the type of the object is wrong, and nobody knows which. So nothing is told of the unit and the
/// range that the kind would need, nor of the input, the object or the command.
#[test]
fn a_kind_that_does_not_fit_its_object_is_the_one_finding() {
    for (table, path, line) in [
        ("# status", "points[1].kind", "kind = \"number\" # wrong"),
        ("# status", "points[1].kind", "kind = \"text\" # wrong"),
        ("# mode", "points[4].kind", "kind = \"number\" # wrong"),
        (
            "# temperature",
            "points[2].kind",
            "kind = \"boolean\" # wrong",
        ),
    ] {
        let key = "kind";
        assert_found(&set(table, key, line), &[("# wrong", path, "KindOfObject")]);
    }
    // The damper may be commanded, and an input may not.
    let text = set("# damper", "object_type", "object_type = \"binary-input\"");
    assert_found(
        &text,
        &[(
            "kind = \"number\"\nunit = \"none\"",
            "points[3].kind",
            "KindOfObject",
        )],
    );
}

#[test]
fn a_field_that_says_nothing_beside_another_is_refused() {
    for (table, path, beside, line) in [
        (
            "# mode",
            "points[4]",
            "kind = \"multistate\"",
            "unit = \"DEG_C\"",
        ),
        (
            "# mode",
            "points[4]",
            "kind = \"multistate\"",
            "scale = \"absolute\"",
        ),
        ("# note", "points[5]", "kind = \"text\"", "unit = \"none\""),
        (
            "# note",
            "points[5]",
            "kind = \"text\"",
            "scale = \"absolute\"",
        ),
        ("# note", "points[5]", "kind = \"text\"", "range = [1, 3]"),
        (
            "# command",
            "points[0]",
            "kind = \"boolean\"",
            "unit = \"none\"",
        ),
        (
            "# command",
            "points[0]",
            "kind = \"boolean\"",
            "scale = \"absolute\"",
        ),
        (
            "# command",
            "points[0]",
            "kind = \"boolean\"",
            "range = [0, 1]",
        ),
        (
            "# damper",
            "points[3]",
            "unit = \"none\"",
            "scale = \"absolute\"",
        ),
    ] {
        let key = |line: &str| line.split(" = ").next().unwrap().to_owned();
        let text = set(table, &key(beside), &format!("{beside}\n{line} # extra"));
        let path = format!("{path}.{}", key(line));
        assert_found(&text, &[("# extra", &path, "NotWith")]);
    }
    // A reason for what is not done.
    for line in ["device_fault = \"hold\"", ""] {
        let text = set("# of command", "device_fault", line);
        let key = "rule.inputs[0].device_fault_reason";
        assert_found(&text, &[("device_fault_reason", key, "NotWith")]);
    }
}

#[test]
fn a_file_cannot_say_that_the_table_is_confirmed_without_who_and_when() {
    let text = set("[level_table]", "confirmed_by", "");
    let text = set_in(&text, "[level_table]", "confirmed_at", "");
    assert_found(
        &text,
        &[
            ("[level_table]", "level_table.confirmed_by", "NeededBy"),
            ("[level_table]", "level_table.confirmed_at", "NeededBy"),
        ],
    );
    // A moment needs its offset: the box and the person may be in different time zones.
    for value in [
        "2026-12-19T14:30:00",
        "2026-12-19",
        "14:30:00",
        "1969-07-20T20:17:40Z",
    ] {
        let line = format!("confirmed_at = {value}");
        assert_refuses("[level_table]", "level_table", &line, "NotAnInstant");
    }
}

#[test]
fn who_and_when_beside_a_table_that_is_not_confirmed_contradict_it() {
    let text = set("[level_table]", "confirmed", "confirmed = false");
    assert_found(
        &text,
        &[
            ("confirmed_by", "level_table.confirmed_by", "NotWith"),
            ("confirmed_at", "level_table.confirmed_at", "NotWith"),
        ],
    );
}

/// Four letters of Unicode are fillers of Hangul syllables. Alone they look like an empty text.
#[test]
fn a_text_of_letters_that_nobody_can_see_is_refused() {
    let unseen = ('\0'..=char::MAX).filter(|ch| {
        let is_seen = kelva_base::text::can_be_seen(ch.encode_utf8(&mut [0; 4]));
        ch.is_alphanumeric() && !is_seen
    });
    let unseen: Vec<char> = unseen.collect();
    assert_eq!(unseen, ['\u{115F}', '\u{1160}', '\u{3164}', '\u{FFA0}']);
    let all: String = unseen.iter().collect();
    for value in unseen.iter().map(char::to_string).chain([all]) {
        for (table, path, key) in [
            ("# mode", "points[4]", "name"),
            ("[level_table]", "level_table", "confirmed_by"),
            ("# of command", "rule.inputs[0]", "device_fault_reason"),
        ] {
            assert_refuses(table, path, &format!("{key} = \"{value}\""), "UnusableText");
            accepted(&set(table, key, &format!("{key} = \"{value}a\"")));
        }
    }
}
