//! Parts that are sound and do not fit together: the third pass.

use kelva_base::id::kind::Point;

use crate::fixture::{
    COMMAND, STATUS, accepted, assert_found, assert_found_at, edit, good, id, line_of, refused,
    set, set_in,
};

#[test]
fn two_points_cannot_be_the_same_object() {
    let text = set("# status", "object_type", "object_type = \"binary-output\"");
    let text = set_in(
        &text,
        "# status",
        "object_instance",
        "object_instance = 1 # again",
    );
    assert_found(
        &text,
        &[("# again", "points[1].object_instance", "DuplicateAddress")],
    );
    let refused = refused(&text);
    let first = line_of(&text, "object_instance = 1");
    assert!(
        refused
            .to_string()
            .contains(&format!("the point in line {first} has"))
    );
    // The same instance of another type is another object.
    accepted(&set("# status", "object_instance", "object_instance = 1"));
}

#[test]
fn the_node_the_device_and_the_broadcast_have_an_address_each() {
    for (table, path, line) in [
        (
            "[network]",
            "network.broadcast",
            "broadcast = \"192.0.2.10\"",
        ),
        // On another port as well.
        (
            "[device]",
            "device.address",
            "address = \"192.0.2.10:47809\"",
        ),
        (
            "[device]",
            "device.address",
            "address = \"192.0.2.255:47808\"",
        ),
    ] {
        let key = line.split(" = ").next().unwrap();
        assert_found(&set(table, key, line), &[(line, path, "SameAddress")]);
    }
    // The other way round, the finding is still at the later one, and it names the first.
    let text = set("[network]", "interface", "interface = \"192.0.2.255\"");
    assert_found(
        &text,
        &[("broadcast = ", "network.broadcast", "SameAddress")],
    );
    let first = format!(
        "the same address is in line {}, network.interface",
        line_of(&text, "interface")
    );
    assert!(refused(&text).to_string().contains(&first));
}

/// Loopback addresses are for a device that is simulated on the same machine.
#[test]
fn the_addresses_are_all_on_the_loopback_interface_or_none_is() {
    let keys = ["network.interface", "network.broadcast", "device.address"];
    let real = ["192.0.2.10", "192.0.2.255", "192.0.2.20:47808"];
    let loopback = ["127.0.0.1", "127.0.0.1", "127.0.0.1:47809"];
    for (odd, key) in keys.iter().enumerate() {
        for (most, other) in [(real, loopback), (loopback, real)] {
            let mut text = good();
            for (at, old) in real.iter().enumerate() {
                let new = if at == odd { other[at] } else { most[at] };
                text = edit(&text, &format!("{old:?}"), &format!("{new:?} # {at}"));
            }
            assert_found(&text, &[(&format!("# {odd}"), key, "OnlySomeLoopback")]);
        }
    }
    let on_loopback = |device: &str| {
        good()
            .replace("192.0.2.10", "127.0.0.1")
            .replace("192.0.2.255", "127.0.0.1")
            .replace("192.0.2.20:47808", device)
    };
    accepted(&on_loopback("127.0.0.1:47809"));
    accepted(&on_loopback("127.0.0.2:47808"));
    let text = on_loopback("127.0.0.1:47808");
    assert_found(&text, &[("address = ", "device.address", "SameAddress")]);
}

#[test]
fn a_point_on_an_input_object_cannot_be_commanded() {
    for (point, table, object_type) in [
        (2, "# status", "binary-input"),
        (3, "# temperature", "analog-input"),
        (5, "# mode", "multi-state-input"),
    ] {
        let text = set(
            table,
            "object_type",
            &format!("object_type = {object_type:?}"),
        );
        let entry = format!("  \"{}\",\n", id::<Point>(point));
        let text = edit(&text, "points = [\n", &format!("points = [\n{entry}"));
        assert_found(&text, &[(&entry, "allow_list.points[0]", "TakesNoCommand")]);
    }
}

/// The object can be written, and still the node has no command for it. The command path would refuse it when the
/// node starts, and then nothing that the node wrote before would end.
#[test]
fn a_point_that_holds_text_cannot_be_commanded() {
    let entry = format!("  \"{}\",\n", id::<Point>(6));
    let text = edit(&good(), "points = [\n", &format!("points = [\n{entry}"));
    let expected = [(&*entry, "allow_list.points[0]", "TextTakesNoCommand")];
    assert_found(&text, &expected);
}

/// The finding is at the level that breaks the rule, and only the first one is told.
#[test]
fn a_level_table_that_the_command_path_would_not_take_is_refused() {
    for (level, priority, words) in [
        // For life safety, for the protection of equipment, for the device itself, and the one of a write
        // without a priority.
        ("emergency", 1, "the level emergency cannot have the slot 1"),
        ("emergency", 2, "the level emergency cannot have the slot 2"),
        ("emergency", 5, "the level emergency cannot have the slot 5"),
        ("emergency", 6, "the level emergency cannot have the slot 6"),
        ("schedule", 16, "the level schedule cannot have the slot 16"),
        ("operator", 7, "emergency"),
        ("demand", 4, "operator"),
        ("schedule", 3, "sequence"),
    ] {
        let line = format!("{level} = {priority} # wrong");
        let text = set("[level_table.", level, &line);
        let key = format!("level_table.priorities.{level}");
        assert_found(&text, &[("# wrong", &key, "LevelTable")]);
        let told = refused(&text).to_string();
        assert!(told.contains(words), "{told}");
        assert!(told.contains("3, 4 or from 7 to 15"), "{told}");
    }
    // The other priorities that nobody else has by the rules of the table.
    let text = set("[level_table.", "emergency", "emergency = 3");
    accepted(&set_in(&text, "[level_table.", "operator", "operator = 4"));
}

/// The driver reads every 5 seconds and waits 3 seconds for an answer.
#[test]
fn a_point_outlasts_one_missed_read() {
    for seconds in [1, 5, 12] {
        let line = format!("stale_after_seconds = {seconds} # short");
        let text = set("# mode", "stale_after_seconds", &line);
        let key = "points[4].stale_after_seconds";
        assert_found(&text, &[("# short", key, "NoRoomForAMissedRead")]);
        let problem = refused(&text).findings[0].problem.to_string();
        assert!(problem.contains("at least 13 s"), "{problem}");
    }
    accepted(&set(
        "# mode",
        "stale_after_seconds",
        "stale_after_seconds = 13",
    ));
}

/// The shortest delay of the rule is 15 seconds.
#[test]
fn an_input_whose_value_lasts_as_long_as_the_delay_of_the_rule_cannot_be_bound() {
    for (table, key, input) in [
        ("# command", "points[0].stale_after_seconds", COMMAND),
        ("# status", "points[1].stale_after_seconds", STATUS),
    ] {
        for seconds in [15, 16, 900] {
            let line = format!("stale_after_seconds = {seconds} # slow");
            let text = set(table, "stale_after_seconds", &line);
            assert_found(&text, &[("# slow", key, "RefreshedTooSlowly")]);
            let problem = refused(&text).findings[0].problem.to_string();
            let begin = "cannot bind: input refreshed too slowly for this rule";
            assert!(problem.starts_with(begin), "{problem}");
            assert!(
                problem.contains(input) && problem.contains("below 15 s"),
                "{problem}"
            );
        }
        for seconds in [13, 14] {
            let line = format!("stale_after_seconds = {seconds}");
            accepted(&set(table, "stale_after_seconds", &line));
        }
    }
}

/// Each of them may grow older than the rule allows, and that is no mistake: the point is the wrong one.
#[test]
fn a_point_of_another_kind_cannot_feed_an_input() {
    for number in [3, 4, 5, 6] {
        let line = format!("point = \"{}\"", id::<Point>(number));
        let text = set("# of status", "point", &line);
        assert_found(&text, &[(&line, "rule.inputs[1].point", "NotBindable")]);
        assert!(refused(&text).to_string().contains(STATUS));
    }
}

/// Only what follows from another mistake is left out.
#[test]
fn a_slow_input_is_told_beside_other_mistakes_in_its_point_and_in_the_other_input() {
    let text = set("# command", "name", "name = 7 # 1");
    let slow = "stale_after_seconds = 15 # 2";
    let text = set_in(&text, "# command", "stale_after_seconds", slow);
    let line = format!("point = \"{}\" # 3", id::<Point>(5));
    let text = set_in(&text, "# of status", "point", &line);
    assert_found(
        &text,
        &[
            ("# 1", "points[0].name", "WrongType"),
            ("# 2", "points[0].stale_after_seconds", "RefreshedTooSlowly"),
            ("# 3", "rule.inputs[1].point", "NotBindable"),
        ],
    );
}

/// The runtime goes by the order of the inputs in the rule, so it may be the first one in the file.
#[test]
fn one_point_cannot_feed_two_inputs() {
    let line = format!("point = \"{}\" # again", id::<Point>(1));
    let text = set("# of status", "point", &line);
    let twice = line_of(&text, "# of command") + 2;
    assert_found_at(&text, &[(twice, "rule.inputs[0].point", "NotBindable")]);
    let problem = refused(&text).to_string();
    assert!(
        problem.contains(COMMAND) && problem.contains(STATUS),
        "{problem}"
    );
}

#[test]
fn both_inputs_are_told_when_neither_fits() {
    let text = set(
        "# of command",
        "point",
        &format!("point = \"{}\" # a", id::<Point>(5)),
    );
    let line = format!("point = \"{}\" # b", id::<Point>(6));
    let text = set_in(&text, "# of status", "point", &line);
    assert_found(
        &text,
        &[
            ("# a", "rule.inputs[0].point", "NotBindable"),
            ("# b", "rule.inputs[1].point", "NotBindable"),
        ],
    );
}

#[test]
fn ten_mistakes_are_ten_findings_each_with_its_line() {
    let nothing = id::<Point>(99);
    let mut text = good();
    for (after, key, new) in [
        ("[network]", "port", "port = 0 # 1"),
        ("[device]", "instance", "# 2"),
        (
            "# command",
            "stale_after_seconds",
            "stale_after_seconds = 15 # 3",
        ),
        ("# status", "name", "name = 7 # 4"),
        ("# temperature", "unit", "unit = \"NO_SUCH_UNIT\" # 5"),
        (
            "# mode",
            "object_instance",
            "object_instance = 5\ncolour = \"red\" # 6",
        ),
        ("[rule]", "program_key", "program_key = \"0\" # 7"),
        (
            "# of status",
            "point",
            &format!("point = \"{nothing}\" # 8"),
        ),
        ("[level_table]", "confirmed_by", ""),
        ("[api]", "address", "address = \"192.0.2.10:80\" # 10"),
    ] {
        text = set_in(&text, after, key, new);
    }
    assert_found(
        &text,
        &[
            ("# 1\n", "network.port", "OutOfRange"),
            ("[device]", "device.instance", "Missing"),
            ("# 3", "points[0].stale_after_seconds", "RefreshedTooSlowly"),
            ("# 4", "points[1].name", "WrongType"),
            ("# 5", "points[2].unit", "NotOneOf"),
            ("# 6", "points[4].colour", "UnknownKey"),
            ("# 7", "rule.program_key", "OtherProgram"),
            ("# 8", "rule.inputs[1].point", "NoSuchPoint"),
            ("[level_table]", "level_table.confirmed_by", "NeededBy"),
            ("# 10", "api.address", "NotLoopback"),
        ],
    );
    let refused = refused(&text);
    assert_eq!(refused.to_string().lines().count(), 11);
    assert!(refused.to_string().ends_with("10 findings"));
}
