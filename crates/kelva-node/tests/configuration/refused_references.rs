//! References that lead to nothing, and things that are there twice: the second pass.

use kelva_base::id::kind::{Device, Point};

use crate::fixture::{
    COMMAND, RULE, STATUS, assert_found, assert_found_at, edit, found, good, id, line_of, refused,
    set, set_in,
};

#[test]
fn two_points_cannot_have_one_id() {
    let line = format!("id = \"{}\"", id::<Point>(2));
    let text = set("# mode", "id", &line);
    let twice = line_of(&text, "[[points]] # mode") + 1;
    assert_found_at(&text, &[(twice, "points[4].id", "Duplicate")]);
    let problem = refused(&text).findings[0].problem.to_string();
    let first = line_of(&text, &line);
    assert_eq!(problem, format!("line {first} has the same one already"));
}

/// The fan status has the id of another point by a slip, so nothing has the id that the rule names. And the
/// other way round: the command is on the point that has the slip. The one finding is the second id.
#[test]
fn a_duplicate_id_is_the_one_finding_whatever_refers_to_the_two_points() {
    for (slip, of, second) in [
        ("# status", 1, "points[1].id"),
        ("# damper", 5, "points[4].id"),
        ("# command", 3, "points[2].id"),
        ("# temperature", 1, "points[2].id"),
    ] {
        let text = set(slip, "id", &format!("id = \"{}\"", id::<Point>(of)));
        let found = found(&text);
        let [(_, key, name)] = found.as_slice() else {
            panic!("{slip}: {found:?}");
        };
        assert_eq!((key.as_str(), name.as_str()), (second, "Duplicate"));
    }
}

#[test]
fn a_reference_to_a_point_or_a_device_that_the_file_does_not_have_is_refused() {
    let nothing = id::<Point>(99);
    let line = format!("point = \"{nothing}\"");
    let text = set("# of status", "point", &line);
    assert_found(&text, &[(&line, "rule.inputs[1].point", "NoSuchPoint")]);

    let entry = format!("  \"{nothing}\",\n");
    let text = edit(&good(), "points = [\n", &format!("points = [\n{entry}"));
    assert_found(&text, &[(&entry, "allow_list.points[0]", "NoSuchPoint")]);

    let line = format!("device = \"{}\"", id::<Device>(2));
    let text = set("# mode", "device", &line);
    assert_found(&text, &[(&line, "points[4].device", "NoSuchDevice")]);
}

/// The reference may be to the point whose id is wrong. One mistake gives one finding.
#[test]
fn no_reference_is_called_dangling_while_the_id_of_a_point_cannot_be_read() {
    let text = set("# status", "id", "id = \"pt_oops\"");
    assert_found(&text, &[("id = \"pt_oops\"", "points[1].id", "NotAnId")]);
    let text = set("# status", "id", "");
    assert_found(&text, &[("# status", "points[1].id", "Missing")]);
}

#[test]
fn a_point_is_once_on_the_allow_list() {
    let entry = format!("  \"{}\",\n", id::<Point>(1));
    let text = edit(&good(), "points = [\n", &format!("points = [\n{entry}"));
    let first = line_of(&text, &entry);
    assert_found_at(&text, &[(first + 1, "allow_list.points[1]", "Duplicate")]);
    let problem = refused(&text).findings[0].problem.to_string();
    assert_eq!(problem, format!("line {first} has the same one already"));
}

#[test]
fn only_the_rule_of_this_build_and_its_own_program_are_taken() {
    let text = set("[rule]", "library_id", "library_id = \"AHU-9999\"");
    assert_found(&text, &[("AHU-9999", "rule.library_id", "NoSuchRule")]);
    let text = set("[rule]", "library_id", "library_id = \"ahu-0039\"");
    assert_found(&text, &[("ahu-0039", "rule.library_id", "NoSuchRule")]);

    // Every other rule of the library is there and cannot be chosen.
    let others = open_control_library::bundles()
        .iter()
        .map(|bundle| bundle.id());
    let other = others.into_iter().find(|id| *id != RULE).unwrap();
    let line = format!("library_id = {other:?}");
    let text = set("[rule]", "library_id", &line);
    assert_found(&text, &[(&line, "rule.library_id", "RuleNotOffered")]);

    let key = crate::fixture::program_key();
    for wrong in [
        "0".repeat(64),
        key.to_uppercase(),
        key[1..].to_owned(),
        String::new(),
    ] {
        let line = format!("program_key = \"{wrong}\"");
        let text = set("[rule]", "program_key", &line);
        assert_found(&text, &[(&line, "rule.program_key", "OtherProgram")]);
        // The one to write is in the finding.
        assert!(refused(&text).to_string().contains(&key));
    }
}

#[test]
fn every_input_of_the_rule_is_bound_once_and_no_other_is() {
    // The table of one input is gone.
    let text = good();
    let begin = text.find("[[rule.inputs]] # of status").unwrap();
    let end = text.find("[level_table]").unwrap();
    let text = format!("{}{}", &text[..begin], &text[end..]);
    assert_found(&text, &[("[rule]", "rule.inputs", "InputNotBound")]);
    assert!(refused(&text).to_string().contains(STATUS));

    // Both tables name the same input. The other has no point, and that is told as well.
    let line = format!("input = \"{COMMAND}\"");
    let text = set("# of status", "input", &line);
    let twice = line_of(&text, "# of status") + 1;
    let rule = line_of(&text, "[rule]");
    assert_found_at(
        &text,
        &[
            (rule, "rule.inputs", "InputNotBound"),
            (twice, "rule.inputs[1].input", "Duplicate"),
        ],
    );

    // A slip in the name is one mistake, and the finding has the right names.
    let text = set("# of status", "input", "input = \"Fan_Status\"");
    assert_found(
        &text,
        &[("Fan_Status", "rule.inputs[1].input", "NoSuchInput")],
    );
    let problem = refused(&text).to_string();
    assert!(
        problem.contains(COMMAND) && problem.contains(STATUS),
        "{problem}"
    );

    let text = good();
    let end = text.find("[level_table]").unwrap();
    let text = format!(
        "{}[[rule.inputs]]\ninput = \"Extra\"\npoint = \"{}\"\n\n{}",
        &text[..end],
        id::<Point>(6),
        &text[end..]
    );
    assert_found(
        &text,
        &[("\"Extra\"", "rule.inputs[2].input", "NoSuchInput")],
    );
}

#[test]
fn a_rule_with_an_empty_list_of_inputs_is_refused() {
    let text = good();
    let begin = text.find("[[rule.inputs]] # of command").unwrap();
    let end = text.find("[level_table]").unwrap();
    let text = format!("{}inputs = []\n\n{}", &text[..begin], &text[end..]);
    let unbound = ("[rule]", "rule.inputs", "InputNotBound");
    assert_found(&text, &[unbound, unbound]);
}

/// The text of the file is shown cleaned and cut, and in quotation marks.
#[test]
fn a_finding_shows_text_of_the_file_so_that_a_terminal_can_take_it() {
    let hostile = format!("\\u001B[2J\\u202E\\nline 1: ok{}", "x".repeat(500));
    let text = set(
        "[rule]",
        "library_id",
        &format!("library_id = \"{hostile}\""),
    );
    let text = set_in(&text, "# mode", "kind", &format!("kind = \"{hostile}\""));
    let text = edit(&text, "[store]\n", &format!("[store]\n\"{hostile}\" = 1\n"));
    let refused = refused(&text);
    assert_eq!(refused.findings.len(), 3, "{refused}");
    for finding in &refused.findings {
        let shown = finding.to_string();
        assert!(!shown.contains(char::is_control), "{shown:?}");
        assert!(!shown.contains('\u{202E}'), "{shown:?}");
        assert!(shown.contains("(cut)") && shown.len() < 400, "{shown:?}");
    }
}
