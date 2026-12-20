//! References that lead to nothing, and things that are there twice: the second pass.

use kelva_base::id::kind::{Device, Point};
use kelva_node::configuration::Pass;

use crate::fixture::{
    COMMAND, RULE, STATUS, assert_found, edit, found, good, id, line_of, refused, set, set_in,
};

#[test]
fn two_points_cannot_have_one_id() {
    let line = format!("id = \"{}\"", id::<Point>(2));
    let text = set("# mode", "id", &line);
    let twice = line_of(&text, "[[points]] # mode") + 1;
    assert_eq!(
        found(&text),
        [(twice, "points[4].id".to_owned(), "duplicate_id")]
    );
    let problem = refused(&text).findings[0].problem.to_string();
    let first = line_of(&text, &line);
    assert_eq!(problem, format!("line {first} has the same id"));
}

#[test]
fn a_reference_to_a_point_or_a_device_that_the_file_does_not_have_is_refused() {
    let nothing = id::<Point>(99);
    let line = format!("point = \"{nothing}\"");
    let text = set("# of status", "point", &line);
    assert_found(&text, &[(&line, "rule.inputs[1].point", "no_such_point")]);
    assert_eq!(refused(&text).findings[0].pass, Pass::References);

    let entry = format!("  \"{nothing}\",\n");
    let text = edit(&good(), "points = [\n", &format!("points = [\n{entry}"));
    assert_found(&text, &[(&entry, "allow_list.points[0]", "no_such_point")]);

    let line = format!("device = \"{}\"", id::<Device>(2));
    let text = set("# mode", "device", &line);
    assert_found(&text, &[(&line, "points[4].device", "no_such_device")]);
}

/// The reference may be to the point whose id is wrong. One mistake gives one finding.
#[test]
fn no_reference_is_called_dangling_while_the_id_of_a_point_cannot_be_read() {
    let text = set("# status", "id", "id = \"pt_oops\"");
    assert_found(&text, &[("id = \"pt_oops\"", "points[1].id", "not_an_id")]);
    let text = set("# status", "id", "");
    assert_found(&text, &[("# status", "points[1].id", "missing")]);
}

#[test]
fn a_point_is_once_on_the_allow_list() {
    let entry = format!("  \"{}\",\n", id::<Point>(1));
    let text = edit(&good(), "points = [\n", &format!("points = [\n{entry}"));
    let first = line_of(&text, &entry);
    let twice = (
        first + 1,
        "allow_list.points[1]".to_owned(),
        "duplicate_entry",
    );
    assert_eq!(found(&text), [twice]);
    let problem = refused(&text).findings[0].problem.to_string();
    assert_eq!(problem, format!("line {first} names this point already"));
}

#[test]
fn only_the_rule_of_this_build_and_its_own_program_are_taken() {
    let text = set("[rule]", "library_id", "library_id = \"AHU-9999\"");
    assert_found(&text, &[("AHU-9999", "rule.library_id", "no_such_rule")]);
    let text = set("[rule]", "library_id", "library_id = \"ahu-0039\"");
    assert_found(&text, &[("ahu-0039", "rule.library_id", "no_such_rule")]);

    // Every other rule of the library is there and cannot be chosen.
    let others = open_control_library::bundles()
        .iter()
        .map(|bundle| bundle.id());
    let other = others.into_iter().find(|id| *id != RULE).unwrap();
    let line = format!("library_id = {other:?}");
    let text = set("[rule]", "library_id", &line);
    assert_found(&text, &[(&line, "rule.library_id", "rule_not_offered")]);

    let key = crate::fixture::program_key();
    for wrong in [
        "0".repeat(64),
        key.to_uppercase(),
        key[1..].to_owned(),
        String::new(),
    ] {
        let line = format!("program_key = \"{wrong}\"");
        let text = set("[rule]", "program_key", &line);
        assert_found(&text, &[(&line, "rule.program_key", "other_program")]);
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
    assert_found(&text, &[("[rule]", "rule.inputs", "input_not_bound")]);
    assert!(refused(&text).to_string().contains(STATUS));

    // Both tables name the same input. The other has no point, and that is told as well.
    let line = format!("input = \"{COMMAND}\"");
    let text = set("# of status", "input", &line);
    let twice = line_of(&text, "# of status") + 1;
    assert_eq!(
        found(&text),
        [
            (
                line_of(&text, "[rule]"),
                "rule.inputs".to_owned(),
                "input_not_bound"
            ),
            (
                twice,
                "rule.inputs[1].input".to_owned(),
                "input_bound_twice"
            ),
        ]
    );

    // A slip in the name is one mistake, and the finding has the right names.
    let text = set("# of status", "input", "input = \"Fan_Status\"");
    assert_found(
        &text,
        &[("Fan_Status", "rule.inputs[1].input", "no_such_input")],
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
        &[("\"Extra\"", "rule.inputs[2].input", "no_such_input")],
    );
}

#[test]
fn a_rule_with_an_empty_list_of_inputs_is_refused() {
    let text = good();
    let begin = text.find("[[rule.inputs]] # of command").unwrap();
    let end = text.find("[level_table]").unwrap();
    let text = format!("{}inputs = []\n\n{}", &text[..begin], &text[end..]);
    let unbound = (
        line_of(&text, "[rule]"),
        "rule.inputs".to_owned(),
        "input_not_bound",
    );
    assert_eq!(found(&text), [unbound.clone(), unbound]);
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
