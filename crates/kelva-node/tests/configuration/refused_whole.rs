//! Parts that are sound and do not fit together: the third pass.

use kelva_base::id::kind::Point;
use kelva_node::configuration::Pass;

use crate::fixture::{
    accepted, assert_found, edit, found, good, id, line_of, refused, set, set_in,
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
        &[("# again", "points[1].object_instance", "duplicate_address")],
    );
    let refused = refused(&text);
    let first = line_of(&text, "object_instance = 1");
    assert!(
        refused
            .to_string()
            .contains(&format!("the point in line {first} has"))
    );
    assert_eq!(refused.findings[0].pass, Pass::WholeFile);
    // The same instance of another type is another object.
    accepted(&set("# status", "object_instance", "object_instance = 1"));
}

#[test]
fn the_address_of_the_device_is_neither_that_of_the_node_nor_that_of_all() {
    let line = "address = \"192.0.2.10:47808\"";
    let text = set("[device]", "address", line);
    assert_found(&text, &[(line, "device.address", "own_address")]);
    // Another program on the same machine has another port.
    accepted(&set(
        "[device]",
        "address",
        "address = \"192.0.2.10:47809\"",
    ));
    let line = "address = \"192.0.2.255:47808\"";
    let text = set("[device]", "address", line);
    assert_found(&text, &[(line, "device.address", "address_of_all")]);
}

#[test]
fn a_point_on_an_input_object_cannot_be_commanded() {
    let entry = format!("  \"{}\",\n", id::<Point>(2));
    let text = edit(&good(), "points = [\n", &format!("points = [\n{entry}"));
    assert_found(
        &text,
        &[(&entry, "allow_list.points[0]", "takes_no_command")],
    );
}

/// The driver reads every 5 seconds and waits 3 seconds for an answer.
#[test]
fn a_point_outlasts_one_missed_read() {
    for seconds in [1, 5, 12] {
        let line = format!("stale_after_seconds = {seconds} # short");
        let text = set("# mode", "stale_after_seconds", &line);
        let key = "points[4].stale_after_seconds";
        assert_found(&text, &[("# short", key, "no_room_for_a_missed_read")]);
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
        (
            "# command",
            "points[0].stale_after_seconds",
            crate::fixture::COMMAND,
        ),
        (
            "# status",
            "points[1].stale_after_seconds",
            crate::fixture::STATUS,
        ),
    ] {
        for seconds in [15, 16, 900] {
            let line = format!("stale_after_seconds = {seconds} # slow");
            let text = set(table, "stale_after_seconds", &line);
            assert_found(&text, &[("# slow", key, "refreshed_too_slowly")]);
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

#[test]
fn a_point_of_another_kind_cannot_feed_an_input() {
    for (number, stale) in [
        (3, "# temperature"),
        (4, "# damper"),
        (5, "# mode"),
        (6, "# note"),
    ] {
        let line = format!("point = \"{}\"", id::<Point>(number));
        let text = set("# of status", "point", &line);
        // Fresh enough, so that only its kind is wrong.
        let text = set_in(
            &text,
            stale,
            "stale_after_seconds",
            "stale_after_seconds = 14",
        );
        assert_found(&text, &[(&line, "rule.inputs[1].point", "not_bindable")]);
        assert!(refused(&text).to_string().contains(crate::fixture::STATUS));
    }
}

/// The runtime goes by the order of the inputs in the rule, so it may be the first one in the file.
#[test]
fn one_point_cannot_feed_two_inputs() {
    let line = format!("point = \"{}\" # again", id::<Point>(1));
    let text = set("# of status", "point", &line);
    let twice = line_of(&text, "# of command") + 2;
    let problem = (twice, "rule.inputs[0].point".to_owned(), "not_bindable");
    assert_eq!(found(&text), [problem]);
    let problem = refused(&text).to_string();
    assert!(
        problem.contains(crate::fixture::COMMAND) && problem.contains(crate::fixture::STATUS),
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
    let text = set_in(
        &text,
        "# mode",
        "stale_after_seconds",
        "stale_after_seconds = 14",
    );
    let text = set_in(
        &text,
        "# note",
        "stale_after_seconds",
        "stale_after_seconds = 14",
    );
    assert_found(
        &text,
        &[
            ("# a", "rule.inputs[0].point", "not_bindable"),
            ("# b", "rule.inputs[1].point", "not_bindable"),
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
        ("# temperature", "unit", "unit = \"DEG_F\" # 5"),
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
            ("# 1\n", "network.port", "out_of_range"),
            ("[device]", "device.instance", "missing"),
            (
                "# 3",
                "points[0].stale_after_seconds",
                "refreshed_too_slowly",
            ),
            ("# 4", "points[1].name", "wrong_type"),
            ("# 5", "points[2].unit", "unknown_value"),
            ("# 6", "points[4].colour", "unknown_key"),
            ("# 7", "rule.program_key", "other_program"),
            ("# 8", "rule.inputs[1].point", "no_such_point"),
            ("[level_table]", "level_table.confirmed_by", "missing"),
            ("# 10", "api.address", "not_loopback"),
        ],
    );
    let refused = refused(&text);
    assert_eq!(refused.to_string().lines().count(), 11);
    assert!(refused.to_string().ends_with("10 findings"));
}
