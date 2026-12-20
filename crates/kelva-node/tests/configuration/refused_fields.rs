//! What a section may not say by itself: the first pass.

use crate::fixture::{assert_found, edit, found, good, id, line_of, refused, set, set_in};
use kelva_base::id::kind::{Device, Equipment, Point};

/// Every line of the good file that the node can do without. All the others are needed.
const DISPENSABLE: [&str; 2] = ["device_fault = ", "out_of_service = "];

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
        let result = kelva_node::configuration::check(rest.as_bytes());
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
    for (table, key, path) in [
        ("[network]", "id", "network.id"),
        ("[network]", "interface", "network.interface"),
        ("[network]", "port", "network.port"),
        ("[network]", "broadcast", "network.broadcast"),
        ("[device]", "id", "device.id"),
        ("[device]", "instance", "device.instance"),
        ("[device]", "address", "device.address"),
        ("[[points]] # damper", "name", "points[3].name"),
        ("[[points]] # damper", "device", "points[3].device"),
        (
            "[[points]] # damper",
            "object_type",
            "points[3].object_type",
        ),
        (
            "[[points]] # damper",
            "object_instance",
            "points[3].object_instance",
        ),
        ("[[points]] # damper", "property", "points[3].property"),
        ("[[points]] # damper", "unit", "points[3].unit"),
        ("[[points]] # damper", "range", "points[3].range"),
        (
            "[[points]] # damper",
            "stale_after_seconds",
            "points[3].stale_after_seconds",
        ),
        ("[[points]] # temperature", "scale", "points[2].scale"),
        ("[[points]] # mode", "range", "points[4].range"),
        ("[[points]] # mode", "id", "points[4].id"),
        ("[rule]", "library_id", "rule.library_id"),
        ("[rule]", "program_key", "rule.program_key"),
        ("[rule]", "equipment", "rule.equipment"),
        (
            "[[rule.inputs]] # of status",
            "point",
            "rule.inputs[1].point",
        ),
        (
            "[[rule.inputs]] # of status",
            "input",
            "rule.inputs[1].input",
        ),
        (
            "[[rule.inputs]] # of command",
            "device_fault_reason",
            "rule.inputs[0].device_fault_reason",
        ),
        ("[level_table]", "confirmed", "level_table.confirmed"),
        ("[level_table]", "confirmed_by", "level_table.confirmed_by"),
        ("[level_table]", "confirmed_at", "level_table.confirmed_at"),
        (
            "[level_table.priorities]",
            "agent",
            "level_table.priorities.agent",
        ),
        ("[store]", "path", "store.path"),
        ("[api]", "address", "api.address"),
    ] {
        assert_found(&set(table, key, ""), &[(table, path, "missing")]);
    }
}

#[test]
fn a_missing_kind_is_the_one_finding_and_its_unit_and_range_are_no_unknown_keys() {
    let text = set("# temperature", "kind", "");
    assert_found(&text, &[("# temperature", "points[2].kind", "missing")]);
}

#[test]
fn every_section_is_needed() {
    let missing: Vec<(usize, String, &str)> = [
        "network",
        "device",
        "points",
        "rule",
        "level_table",
        "allow_list",
        "store",
        "api",
    ]
    .map(|section| (1, section.to_owned(), "missing"))
    .into();
    assert_eq!(found(""), missing);
    assert_eq!(found("# nothing\n"), missing);
}

#[test]
fn a_key_that_the_node_does_not_know_is_refused_wherever_it_is() {
    for (table, path) in [
        ("[network]", "network.extra"),
        ("[device]", "device.extra"),
        ("[[points]] # mode", "points[4].extra"),
        ("[rule]", "rule.extra"),
        ("[[rule.inputs]] # of status", "rule.inputs[1].extra"),
        ("[level_table]", "level_table.extra"),
        ("[level_table.priorities]", "level_table.priorities.extra"),
        ("[allow_list]", "allow_list.extra"),
        ("[store]", "store.extra"),
        ("[api]", "api.extra"),
    ] {
        let text = edit(&good(), table, &format!("{table}\nextra = 1 #"));
        assert_found(&text, &[("extra", path, "unknown_key")]);
    }
    let text = edit(&good(), "# A supply fan.", "extra = 1");
    assert_found(&text, &[("extra", "extra", "unknown_key")]);
    let text = format!("{}[extra]\na = 1\nb = 2\n", good());
    assert_found(&text, &[("[extra]", "extra", "unknown_key")]);
    // One letter off is another key, and so is another case.
    let text = set("[api]", "address", "Address = \"127.0.0.1:8080\"");
    assert_found(
        &text,
        &[
            ("[api]", "api.address", "missing"),
            ("Address", "api.Address", "unknown_key"),
        ],
    );
}

#[test]
fn no_finding_repeats_the_value_of_a_key_that_the_node_does_not_know() {
    let secret = "correct horse battery staple";
    for line in [
        format!("password = \"{secret}\""),
        format!("password = {{ value = \"{secret}\" }}"),
        format!("password = [\"{secret}\"]"),
        // And of one that it knows, of the wrong type.
        format!("port = [\"{secret}\"]"),
    ] {
        let text = if line.starts_with("port") {
            set("[network]", "port", &line)
        } else {
            edit(&good(), "[network]\n", &format!("[network]\n{line}\n"))
        };
        let refused = refused(&text);
        assert!(
            !format!("{refused} {refused:?}").contains("horse"),
            "{refused}"
        );
    }
}

#[test]
fn a_value_of_another_type_is_refused_with_its_line() {
    for (table, key, value, path) in [
        ("[network]", "id", "1", "network.id"),
        ("[network]", "port", "\"47808\"", "network.port"),
        ("[network]", "port", "47808.0", "network.port"),
        ("[device]", "instance", "true", "device.instance"),
        ("# mode", "name", "[\"Operating mode\"]", "points[4].name"),
        ("# mode", "range", "1", "points[4].range"),
        ("# mode", "kind", "4", "points[4].kind"),
        (
            "# mode",
            "stale_after_seconds",
            "60.5",
            "points[4].stale_after_seconds",
        ),
        ("# damper", "range", "{ lowest = 0 }", "points[3].range"),
        (
            "[level_table]",
            "confirmed",
            "\"true\"",
            "level_table.confirmed",
        ),
        ("[level_table]", "confirmed", "1", "level_table.confirmed"),
        (
            "[level_table]",
            "confirmed_at",
            "\"2026-12-19T14:30:00Z\"",
            "level_table.confirmed_at",
        ),
        (
            "[level_table.priorities]",
            "agent",
            "\"12\"",
            "level_table.priorities.agent",
        ),
        ("[store]", "path", "{}", "store.path"),
    ] {
        let line = format!("{key} = {value}");
        assert_found(&set(table, key, &line), &[(&line, path, "wrong_type")]);
    }
    // An entry of a list, and a section.
    let text = set("# damper", "range", "range = [0.0, \"100\"]");
    assert_found(
        &text,
        &[("range = [0.0", "points[3].range[1]", "wrong_type")],
    );
    let text = edit(&good(), "[store]\npath =", "[[store]]\npath =");
    assert_found(&text, &[("[[store]]", "store", "wrong_type")]);
    let text = format!("points = 1\n{}", good().replace("[[points]]", "[[others]]"));
    assert!(found(&text).contains(&(1, "points".to_owned(), "wrong_type")));
}

#[test]
fn a_number_outside_its_range_is_refused() {
    for (table, key, values, path) in [
        (
            "[network]",
            "port",
            &["0", "65536", "-1", "99999999999999999999"][..],
            "network.port",
        ),
        (
            "[device]",
            "instance",
            &["-1", "4194303", "0xFFFF_FFFF"],
            "device.instance",
        ),
        (
            "# mode",
            "object_instance",
            &["-1", "4194303"],
            "points[4].object_instance",
        ),
        (
            "# mode",
            "stale_after_seconds",
            &["0", "-14", "901"],
            "points[4].stale_after_seconds",
        ),
        (
            "[level_table.priorities]",
            "demand",
            &["0", "17", "-7"],
            "level_table.priorities.demand",
        ),
    ] {
        for value in values {
            let line = format!("{key} = {value}");
            assert_found(&set(table, key, &line), &[(&line, path, "out_of_range")]);
        }
    }
    for value in ["inf", "-inf", "nan", "1e999"] {
        let line = format!("range = [{value}, 10.0]");
        let text = set("# damper", "range", &line);
        assert_found(&text, &[(&line, "points[3].range[0]", "out_of_range")]);
    }
    for (value, at) in [("0, 4", 0), ("1, 4294967296", 1)] {
        let line = format!("range = [{value}]");
        let text = set("# mode", "range", &line);
        let path = format!("points[4].range[{at}]");
        assert_found(&text, &[(&line, &path, "out_of_range")]);
    }
}

#[test]
fn a_range_is_two_numbers_that_rise() {
    for value in ["[]", "[1]", "[1, 2, 3]", "[2, 1]", "[2, 2]"] {
        let line = format!("range = {value}");
        for (table, path) in [
            ("# mode", "points[4].range"),
            ("# damper", "points[3].range"),
        ] {
            assert_found(&set(table, "range", &line), &[(&line, path, "not_a_range")]);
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
        "pt_".to_owned(),
    ] {
        let line = format!("id = \"{wrong}\"");
        assert_found(
            &set("# temperature", "id", &line),
            &[(&line, "points[2].id", "not_an_id")],
        );
    }
    let wrong = id::<Device>(1);
    for (table, key, path) in [
        ("[network]", "id", "network.id"),
        ("[rule]", "equipment", "rule.equipment"),
        ("# of status", "point", "rule.inputs[1].point"),
    ] {
        let line = format!("{key} = \"{wrong}\"");
        assert_found(&set(table, key, &line), &[(&line, path, "not_an_id")]);
    }
    let text = edit(
        &good(),
        "points = [\n",
        &format!("points = [\n  \"{wrong}\",\n"),
    );
    let line = line_of(&text, "points = [") + 1;
    assert_eq!(
        found(&text),
        [(line, "allow_list.points[0]".to_owned(), "not_an_id")]
    );
}

#[test]
fn an_address_that_is_not_one_station_is_refused() {
    for (table, key, path, values) in [
        (
            "[network]",
            "interface",
            "network.interface",
            // Every interface at once, a network, many stations, a mask, a port and a name.
            &[
                "0.0.0.0",
                "0.1.2.3",
                "224.0.0.1",
                "255.255.255.0",
                "192.0.2.10:1",
                "eth0",
                "",
            ][..],
        ),
        (
            "[network]",
            "broadcast",
            "network.broadcast",
            &["0.0.0.0", "224.0.0.1", "255.255.255.0", "192.0.2.0/24"],
        ),
        (
            "[device]",
            "address",
            "device.address",
            &[
                "192.0.2.20",
                "192.0.2.20:0",
                "0.0.0.0:47808",
                "255.255.255.255:47808",
                "224.0.0.1:47808",
                "ahu-1.example:47808",
                "[::1]:47808",
                "192.0.2.20:65536",
            ],
        ),
        (
            "[api]",
            "address",
            "api.address",
            &[
                "127.0.0.1",
                "127.0.0.1:0",
                "localhost:8080",
                "8080",
                ":8080",
                "http://127.0.0.1:8080",
            ],
        ),
    ] {
        for value in values {
            let line = format!("{key} = \"{value}\"");
            assert_found(&set(table, key, &line), &[(&line, path, "wrong_form")]);
        }
    }
    let text = set("[network]", "broadcast", "broadcast = \"255.255.255.255\"");
    crate::fixture::accepted(&text);
}

#[test]
fn the_api_opens_on_no_address_that_another_machine_reaches() {
    for value in [
        "0.0.0.0:8080",
        "192.0.2.10:8080",
        "[::]:8080",
        "[::ffff:127.0.0.1]:8080",
    ] {
        let line = format!("address = \"{value}\"");
        assert_found(
            &set("[api]", "address", &line),
            &[(&line, "api.address", "not_loopback")],
        );
    }
}

#[test]
fn a_store_is_one_file_at_an_absolute_path() {
    for value in [
        "",
        "node.db",
        "./node.db",
        "../node.db",
        ":memory:",
        "file:/var/lib/kelva/node.db",
        "/",
        "/var/lib/kelva/",
        "/var/lib/kelva/.",
        "/var/lib/kelva/..",
        "~/node.db",
        "/var/lib/no\\u0000de.db",
        "/var/lib/no\\nde.db",
    ] {
        let line = format!("path = \"{value}\"");
        assert_found(
            &set("[store]", "path", &line),
            &[(&line, "store.path", "wrong_form")],
        );
    }
}

#[test]
fn a_name_that_people_cannot_read_is_refused() {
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
        let line = format!("name = \"{value}\"");
        let text = set("# mode", "name", &line);
        assert_found(&text, &[(&line, "points[4].name", "unusable_text")]);
    }
    let text = set("[level_table]", "confirmed_by", "confirmed_by = \" \"");
    assert_found(
        &text,
        &[("confirmed_by", "level_table.confirmed_by", "unusable_text")],
    );
    let text = set(
        "# of command",
        "device_fault_reason",
        "device_fault_reason = \"-\"",
    );
    assert_found(
        &text,
        &[(
            "device_fault_reason",
            "rule.inputs[0].device_fault_reason",
            "unusable_text",
        )],
    );
    let longest = format!("name = \"{}\"", "n".repeat(256));
    crate::fixture::accepted(&set("# mode", "name", &longest));
}

#[test]
fn a_word_that_the_field_does_not_take_is_refused_with_those_that_it_does() {
    for (table, key, value, path) in [
        ("# mode", "kind", "Multistate", "points[4].kind"),
        (
            "# mode",
            "object_type",
            "multi-state",
            "points[4].object_type",
        ),
        ("# mode", "property", "status-flags", "points[4].property"),
        ("# temperature", "unit", "DEG_F", "points[2].unit"),
        ("# temperature", "scale", "relative", "points[2].scale"),
        (
            "# of command",
            "out_of_service",
            "ignore",
            "rule.inputs[0].out_of_service",
        ),
        (
            "# of command",
            "device_fault",
            "Pass",
            "rule.inputs[0].device_fault",
        ),
    ] {
        let line = format!("{key} = \"{value}\"");
        assert_found(&set(table, key, &line), &[(&line, path, "unknown_value")]);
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
        &[("kind = \"multistate\"", "points[4].kind", "kind_of_object")],
    );
    let text = set("# note", "object_type", "object_type = \"analog-value\"");
    assert_found(
        &text,
        &[("kind = \"text\"", "points[5].kind", "kind_of_object")],
    );
}

#[test]
fn a_field_that_says_nothing_beside_another_is_refused() {
    for (table, after, line, path) in [
        ("# mode", "kind", "unit = \"DEG_C\" #", "points[4].unit"),
        (
            "# mode",
            "kind",
            "scale = \"absolute\" #",
            "points[4].scale",
        ),
        ("# note", "kind", "unit = \"none\" #", "points[5].unit"),
        ("# note", "kind", "range = [1, 3]", "points[5].range"),
        ("# command", "kind", "range = [0, 1]", "points[0].range"),
        (
            "# damper",
            "unit",
            "scale = \"absolute\" #",
            "points[3].scale",
        ),
    ] {
        let text = good();
        let begin = text.find(table).unwrap();
        let begin = begin + text[begin..].find(&format!("\n{after} = ")).unwrap() + 1;
        let text = format!("{}{line}\n{}", &text[..begin], &text[begin..]);
        assert_found(&text, &[(line, path, "not_allowed_here")]);
    }
    // A reason for what is not done.
    let text = set("# of command", "device_fault", "device_fault = \"hold\"");
    let key = "rule.inputs[0].device_fault_reason";
    assert_found(&text, &[("device_fault_reason", key, "not_allowed_here")]);
    let text = set("# of command", "device_fault", "");
    assert_found(&text, &[("device_fault_reason", key, "not_allowed_here")]);
}

#[test]
fn a_file_cannot_say_that_the_table_is_confirmed_without_who_and_when() {
    let text = set("[level_table]", "confirmed_by", "");
    let text = set_in(&text, "[level_table]", "confirmed_at", "");
    assert_found(
        &text,
        &[
            ("[level_table]", "level_table.confirmed_by", "missing"),
            ("[level_table]", "level_table.confirmed_at", "missing"),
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
        let text = set("[level_table]", "confirmed_at", &line);
        assert_found(
            &text,
            &[(&line, "level_table.confirmed_at", "not_an_instant")],
        );
    }
}

#[test]
fn who_and_when_beside_a_table_that_is_not_confirmed_contradict_it() {
    let text = set("[level_table]", "confirmed", "confirmed = false");
    assert_found(
        &text,
        &[
            (
                "confirmed_by",
                "level_table.confirmed_by",
                "not_allowed_here",
            ),
            (
                "confirmed_at",
                "level_table.confirmed_at",
                "not_allowed_here",
            ),
        ],
    );
}
