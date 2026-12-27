//! What a start would publish of the node file on the head that it finds, and what it refuses.

use std::cell::Cell;

use kelva_base::digest::Digest;
use kelva_base::id::kind;
use kelva_base::text::is_unsafe;
use kelva_base::time_zone::Source;
use kelva_model::revision::{ChangedBy, LastChange};
use kelva_model::rows::{Difference, NoDifference, RowId, SiteRows};
use kelva_model::section::Section;
use kelva_node::configuration::{
    At, Configuration, NoChange, NotWanted, Wanted, check, rows_of, time_zone_row,
};
use proptest::option;
use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use serde_json::{Value, json};

use crate::fixture::{Folder, RULE, STATUS, accepted, edit, good, id, name_of, set};
use crate::made_up_zones::{LATER, MadeUpZones};
use crate::random_sites::files;
use crate::rows::{as_json, assert_same, from_json};
use crate::site_store::SiteStore;

fn changed(by: ChangedBy) -> Option<LastChange> {
    let site_revision = Some(1);
    Some(LastChange { site_revision, by })
}

/// That the file of an earlier start has set the time zone.
fn by_the_file() -> Option<LastChange> {
    changed(ChangedBy::NodeFile(Digest::of(b"another file")))
}

/// A store of its own whose head has these rows, each in its section.
struct Head(
    SiteStore,
    #[expect(dead_code, reason = "it goes when the test ends")] Folder,
);

impl Head {
    fn of(records: &Value) -> Self {
        Self::with(records, &[])
    }

    /// With rows of records that nobody has declared as well: a section and those that it has.
    fn with(records: &Value, unknown: &[(Section, Value)]) -> Self {
        let folder = Folder::new();
        let mut store = SiteStore::at(&folder.at("node.db"));
        let rows = from_json(records);
        let sections = Section::ALL.map(|section| {
            let mut records = as_json(&rows, |it| it == section);
            let more = unknown.iter().filter(|(it, _)| *it == section);
            for (_, more) in more {
                let more = more.as_object().unwrap().clone();
                records.as_object_mut().unwrap().extend(more);
            }
            (section, records)
        });
        store.put(&sections);
        Self(store, folder)
    }

    fn wanted(&mut self, file: &Configuration) -> Result<Wanted, NotWanted> {
        Wanted::of(file, self.0.head(&Section::ALL), by_the_file())
    }
}

/// The rows of this file as records.
fn records(text: &str) -> Value {
    as_json(&rows_of(accepted(text).site()).unwrap(), |_| true)
}

/// Every reason of the refusal: the row and the field with the name of the problem, and that there is no difference. The last
/// line of the text counts all of them.
fn reasons(refused: &NotWanted) -> Vec<String> {
    let text = refused.to_string();
    assert!(!text.replace('\n', "").contains(is_unsafe), "{text:?}");
    let of_rows = refused.rows.iter().flat_map(|it| &it.findings);
    let of_rows = of_rows.map(|it| {
        assert!(text.contains(&it.to_string()), "{text}");
        let At::Row(place) = &it.place else {
            panic!("{it}");
        };
        let field = place.field.as_deref().unwrap_or_default();
        format!("{} {field}: {}", place.row.record, name_of(&it.problem))
    });
    let change = refused.change.iter().map(|it| {
        assert!(text.contains(&it.to_string()), "{text}");
        let NoChange::Difference(it) = it else {
            panic!("{it}");
        };
        let (NoDifference::Row { row, .. } | NoDifference::NotRead { row, .. }) = &**it else {
            panic!("{it}");
        };
        format!("{}: no difference", row.record)
    });
    let reasons: Vec<_> = of_rows.chain(change).collect();
    let last = text.lines().next_back().unwrap();
    let count = last.strip_suffix(if reasons.len() == 1 {
        " finding"
    } else {
        " findings"
    });
    assert_eq!(count, Some(&*reasons.len().to_string()), "{text}");
    reasons
}

/// Every line of the rule: what the file names, what the head has, who has set that, and then what the site is to have. In
/// between the operating system gets another copy of the zone data. The zone of the file keeps the data that the check has
/// chosen, and another one gets that of now.
#[test]
fn the_zone_of_a_start_is_the_right_one_of_the_three() {
    use ChangedBy::{NobodyCanSay, NodeFile, SomebodyElse};
    const NOW: &str = "9999b";
    let (file, denver, tokyo) = (NodeFile(Digest::of(b"")), "America/Denver", "Asia/Tokyo");
    let all = [Some(file), Some(SomebodyElse), Some(NobodyCanSay), None];
    let (of_the_file, of_others) = all.split_at(1);
    for (key, head, by, expected, release) in [
        (None, None, &all[..], None, LATER),
        (Some(denver), None, &all, Some(denver), LATER),
        (None, Some(tokyo), &all, Some(tokyo), NOW),
        (Some(denver), Some(denver), &all, Some(denver), LATER),
        (Some(denver), Some(tokyo), of_the_file, Some(denver), LATER),
        (Some(denver), Some(tokyo), of_others, Some(tokyo), NOW),
        // Also when the site has the zone that a file without a key counts with.
        (None, Some("Etc/UTC"), &all, Some("Etc/UTC"), LATER),
    ] {
        let line = key.map_or_else(String::new, |it| format!("time_zone = {it:?}"));
        let text = set("[site]", "time_zone", &line);
        let mut records = records(&text);
        match head {
            Some(zone) => records["setting"]["site.time_zone"] = json!({ "value": zone }),
            None => drop(records.as_object_mut().unwrap().remove("setting")),
        }
        let mut store = Head::of(&records);
        let folder = Folder::new();
        let zones = [denver, tokyo, "Etc/UTC", "UTC"];
        let copy = MadeUpZones::at(folder.at("zones"), LATER, &zones);
        let file = check(text.as_bytes(), &copy.zones()).unwrap();
        copy.is_of(NOW);
        for by in by {
            let zone_changed = by.and_then(changed);
            let head_rows = store.0.head(&Section::ALL);
            let wanted = Wanted::of(&file, head_rows, zone_changed).unwrap();
            let case = format!("{key:?} {head:?} {by:?}");
            let row = wanted.rows.get(&time_zone_row()).map(|it| &it["value"]);
            assert_eq!(row, expected.map(Value::from).as_ref(), "{case}");
            let zone = wanted.site.time_zone().map(|it| it.as_str());
            assert_eq!(zone, expected, "{case}");
            let (zone, data) = (wanted.zone.name().as_str(), wanted.zone.data());
            assert_eq!(zone, expected.unwrap_or("Etc/UTC"), "{case}");
            let data = (data.source(), data.release().as_str());
            assert_eq!(data, (Source::System, release), "{case}");
            let rows: Vec<_> = wanted.difference.rows().iter().map(|it| &it.row).collect();
            let is_changed = (head != expected).then(time_zone_row);
            assert_eq!(rows, Vec::from_iter(&is_changed), "{case}");
            let ignored = wanted.ignored_zone.as_ref();
            let ignored = ignored.map(|it| (it.of_the_file.as_str(), it.of_the_site.as_str()));
            let both = key.zip(expected).filter(|(key, expected)| key != expected);
            assert_eq!(ignored, both, "{case}");
        }
    }
}

/// A zone that somebody else has set, and that this node cannot keep time in. The file would have the right one.
#[test]
fn a_zone_of_the_head_that_this_node_does_not_know_refuses_unless_the_file_replaces_it() {
    let file = accepted(&good());
    let mut without_key = records(&good());
    for (fields, problem) in [
        (json!({ "value": "America/Nowhere" }), "value: NoSuchZone"),
        (json!({ "value": "america/chicago" }), "value: NoSuchZone"),
        (json!({ "value": "right/UTC" }), "value: NotAZoneName"),
        (json!({ "value": 5 }), "value: NotARow"),
        (json!({ "value": "Etc/UTC", "by": "A" }), "by: NotARow"),
        (json!({}), "value: NotARow"),
    ] {
        without_key["setting"]["site.time_zone"] = fields;
        let mut head = Head::of(&without_key);
        let replaced = head.wanted(&file).unwrap();
        assert_eq!(replaced.zone.name().as_str(), "America/Chicago");
        assert_eq!(replaced.difference.rows().len(), 1);
        let kept = |file: &Configuration, head: &mut Head, by| {
            let refused = Wanted::of(file, head.0.head(&Section::ALL), by).unwrap_err();
            assert_eq!(reasons(&refused), [format!("setting {problem}")]);
        };
        kept(&file, &mut head, changed(ChangedBy::SomebodyElse));
        let no_key = accepted(&set("[site]", "time_zone", ""));
        kept(&no_key, &mut head, by_the_file());
    }
}

/// In whatever section, and also when the file has not changed.
#[test]
fn a_record_or_a_setting_that_this_build_does_not_know_refuses_the_start_by_its_name() {
    let file = accepted(&good());
    for section in Section::ALL {
        let sensor = json!({ "sensor": { "se_1": { "name": "Fan" } } });
        let mut head = Head::with(&records(&good()), &[(section, sensor)]);
        let refused = head.wanted(&file).unwrap_err();
        assert_eq!(reasons(&refused), ["sensor : NotARow"], "{section:?}");
        let says = "sensor \"se_1\": there is no such record (no_such_record)\n1 finding";
        assert_eq!(refused.to_string(), says);
    }
    let mut records = records(&good());
    records["setting"]["site.name"] = json!({ "value": "North wing" });
    let refused = Head::of(&records).wanted(&file).unwrap_err();
    assert_eq!(reasons(&refused), ["setting : NoSuchSetting"]);
}

/// The one way to set them is the file, so there would be no way out. The log tells of them, because they are changes.
#[test]
fn wrong_rows_of_the_tables_of_the_file_are_replaced_and_each_of_them_is_a_change() {
    let file = accepted(&good());
    let [three, seven] = [3, 7].map(|it| id::<kind::Point>(it).to_string());
    let device = id::<kind::Device>(2).to_string();
    let network = id::<kind::Network>(2).to_string();
    let rule = format!("{RULE}-2");
    let [status, other] = [STATUS, "other"].map(|it| format!("{RULE}/{it}"));
    let mut head = records(&good());
    // Somebody else has added one of each, and none of them is right.
    head["device"][&device] = json!({ "instance": -1 });
    head["fault_rule"][&rule] = json!({});
    head["network"][&network] = json!({ "broadcast": "192.0.2.256" });
    head["point"][&seven] = json!({ "device": device });
    head["rule_input"][&other] = json!({ "point": seven });
    // And these are not as the file has them.
    head["point"][&three]["lowest"] = json!(90);
    head["point"][&three]["colour"] = json!("red");
    head["rule_input"].as_object_mut().unwrap().remove(&status);
    let mut head = Head::of(&head);
    let wanted = head.wanted(&file).unwrap();
    let rows = wanted.difference.rows().iter();
    let rows: Vec<_> = rows
        .map(|it| (&*it.row.record, &it.row.key, it.after.is_some()))
        .collect();
    let expected = [
        ("device", &device, false),
        ("fault_rule", &rule, false),
        ("network", &network, false),
        ("point", &three, true),
        ("point", &seven, false),
        ("rule_input", &status, true),
        ("rule_input", &other, false),
    ];
    assert_eq!(rows, expected);
    assert_same(&wanted.site, file.site());
    let planned = head.0.plan(&wanted.difference);
    assert!(planned.plan.findings.is_empty(), "{}", planned.plan);
}

/// The plan would find it only after the start is counted and has a draft.
#[test]
fn a_row_of_another_section_that_names_a_point_which_the_file_takes_away_refuses_the_change() {
    let point = id::<kind::Point>(6).to_string();
    let mut head = records(&good());
    head["allow_list_entry"] = json!({ point.clone(): {} });
    let mut head = Head::of(&head);
    let text = good();
    let same = head.wanted(&accepted(&text)).unwrap();
    assert_eq!(same.difference.rows(), []);
    let begin = text.find("[[points]] # note").unwrap();
    let end = text.find("[rule]").unwrap();
    let without = accepted(&edit(&text, &text[begin..end], ""));
    let refused = head.wanted(&without).unwrap_err();
    let says = format!(
        "allow_list_entry \"{point}\": what it names is not there (leads_nowhere)\n1 finding"
    );
    assert_eq!(refused.to_string(), says);
}

#[test]
fn everything_that_is_in_the_way_is_told_at_once_and_each_thing_once() {
    let mut head = records(&good());
    head["setting"]["site.time_zone"]["value"] = json!("America/Nowhere");
    head["setting"]["site.name"] = json!({ "value": "North wing" });
    head["setting"]["site.owner"] = json!({ "value": 5 });
    // It has to go, and no draft can name it.
    head["point"]["two\nlines"] = json!({});
    head["role"] = json!({ "night": {} });
    let pump = |key: &str| json!({ "pump": { key: {} } });
    let unknown = [(Section::Drivers, pump("P1")), (Section::Model, pump("P2"))];
    let mut head = Head::with(&head, &unknown);
    let no_key = accepted(&set("[site]", "time_zone", ""));
    let mut found = reasons(&head.wanted(&no_key).unwrap_err());
    found.sort_unstable();
    let expected = [
        "point: no difference",
        "pump : NotARow",
        "pump : NotARow",
        "role rights: NotARow",
        // Of both of them, although the value of one is wrong too.
        "setting : NoSuchSetting",
        "setting : NoSuchSetting",
        "setting value: NoSuchZone",
        "setting value: NotARow",
    ];
    assert_eq!(found, expected);
}

/// Either can have the name of a person in it, and the debug form of a result is what goes into the log by mistake.
#[test]
fn the_debug_form_of_what_comes_out_has_no_name_and_no_reason_of_the_site() {
    let mut head = records(&good());
    let texts = head.as_object().unwrap().values().flat_map(|rows| {
        let rows = rows.as_object().unwrap().values();
        rows.flat_map(|row| [&row["name"], &row["device_fault_reason"]])
    });
    let texts: Vec<_> = texts.filter_map(Value::as_str).collect();
    let texts: Vec<_> = texts.into_iter().map(str::to_owned).collect();
    assert_eq!(texts.len(), 7);
    let is_silent = |it: &dyn std::fmt::Debug| {
        let shown = format!("{it:?} {it:#?}");
        assert!(texts.iter().all(|text| !shown.contains(text)), "{shown}");
        shown
    };
    let other = accepted(&edit(&good(), "Operating mode", "Mode"));
    let wanted = Head::of(&head).wanted(&other).unwrap();
    let shown = is_silent(&wanted);
    let says = format!("rows: {}, zone: ZoneName", wanted.rows.len());
    assert!(
        shown.contains(&says) && shown.contains("changes: 1"),
        "{shown}"
    );

    let name = json!({ "name": texts[0], "device_fault_reason": texts[6] });
    head["point"]["two\nlines"] = name.clone();
    head["setting"]["site.owner"] = name.clone();
    head["role"] = json!({ "night": name });
    let unknown = [(Section::Model, json!({ "pump": { "P1": name } }))];
    let refused = Head::with(&head, &unknown).wanted(&other).unwrap_err();
    assert!(refused.change.is_some() && refused.rows.is_some());
    let _ = is_silent(&refused);
}

#[test]
fn more_reasons_than_a_person_reads_are_counted_once_each() {
    let mut head = records(&good());
    let many = |fields: Value| {
        (0..130)
            .map(|it| (format!("n{it}"), fields.clone()))
            .collect()
    };
    head["role"] = many(json!({}));
    head["setting"] = many(json!({ "value": "A" }));
    let refused = Head::of(&head).wanted(&accepted(&good())).unwrap_err();
    let rows = refused.rows.unwrap();
    assert_eq!((rows.findings.len(), rows.more), (100, 160));
}

/// A caller that has read only a part of the head. What it did not read is not taken for new.
#[test]
fn a_section_that_was_not_read_is_not_taken_for_an_empty_one() {
    let file = accepted(&good());
    let mut head = records(&good());
    head["role"] = json!({ "night": {} });
    let mut head = Head::of(&head);
    for section in Section::ALL {
        let sections = Section::ALL.into_iter().filter(|it| *it != section);
        let sections: Vec<_> = sections.collect();
        let wanted = Wanted::of(&file, head.0.head(&sections), by_the_file());
        let record = match section {
            Section::Drivers => "device",
            Section::Control => "fault_rule",
            Section::Settings => "setting",
            _ => {
                assert!(wanted.unwrap().difference.rows().is_empty(), "{section:?}");
                continue;
            }
        };
        let expected = format!("{record}: no difference");
        let reasons = reasons(&wanted.unwrap_err());
        assert!(reasons.contains(&expected), "{reasons:?}");
    }
}

/// What the head has beside the tables of the file, right or wrong: a role, a grant of it, and an entry of the allow list
/// for a point that not every file has.
fn others() -> impl Strategy<Value = Value> {
    let role = option::of(option::weighted(0.8, Just(json!(["read"]))));
    (role, option::of(1..=8_u16)).prop_map(|(role, point)| {
        let mut others = json!({});
        if let Some(rights) = role {
            let person = id::<kind::Person>(1).to_string();
            others["role"] = match rights {
                Some(rights) => json!({ "night": { "rights": rights } }),
                None => json!({ "night": {} }),
            };
            others["grant"] = json!({ id::<kind::Grant>(1).to_string(): {
                "principal": person, "role": "night", "given_by": person,
                "scope": id::<kind::Site>(1).to_string(),
            } });
        }
        if let Some(point) = point {
            others["allow_list_entry"] = json!({ id::<kind::Point>(point).to_string(): {} });
        }
        others
    })
}

/// How many cases came to each of these: nothing to change, a plan without a finding, and one with some.
#[derive(Default)]
struct Ends([Cell<u32>; 3]);

/// The head is made of the first file, and then comes the second one.
fn one_after_the_other(first: &str, second: &str, others: &Value, ends: &Ends) {
    let count = |end: usize| ends.0[end].set(ends.0[end].get() + 1);
    let mut head = records(first);
    head.as_object_mut()
        .unwrap()
        .extend(others.as_object().unwrap().clone());
    let was = from_json(&head);
    let mut head = Head::of(&head);
    let [first, second] = [first, second].map(accepted);
    let same = head.wanted(&first).unwrap();
    assert_eq!(same.difference.rows(), []);
    assert_eq!(same.rows, was);
    assert_same(&same.site, first.site());

    // Worked out here by itself: a file that names no zone leaves that of the first one.
    let of_the_file = |row: &RowId| !others.as_object().unwrap().contains_key(&row.record);
    let mut expected: SiteRows = was.clone();
    expected.retain(|row, _| !of_the_file(row) || *row == time_zone_row());
    expected.extend(rows_of(second.site()).unwrap());
    let difference = Difference::of(head.0.head(&Section::ALL), &expected).unwrap();
    if difference.rows().is_empty() {
        count(0);
        assert_eq!(head.wanted(&second).unwrap().difference, difference);
        return;
    }
    // The plan has the last word on what is published.
    let planned = head.0.plan(&difference);
    let wanted = head.wanted(&second);
    if !planned.plan.findings.is_empty() {
        count(2);
        let refused = wanted.unwrap_err();
        let found = refused.rows.unwrap().findings;
        assert_eq!(found.len(), planned.plan.findings.first().len());
        return;
    }
    count(1);
    let wanted = wanted.unwrap();
    assert_eq!(wanted.difference, difference);
    assert_eq!(wanted.rows, expected);
    head.0.publish(&planned, second.file());
    assert_eq!(head.0.head(&Section::ALL).rows(), &expected);
    let again = head.wanted(&second).unwrap();
    assert_eq!(again.difference.rows(), []);
    assert_same(&again.site, &wanted.site);
}

#[test]
fn a_start_publishes_what_the_file_says_and_nothing_else_or_refuses_what_a_plan_would() {
    let ends = Ends::default();
    let (one, other) = (good(), edit(&good(), "Operating mode", "Mode"));
    let wrong = json!({ "role": { "night": {} } });
    one_after_the_other(&one, &one, &wrong, &ends);
    one_after_the_other(&one, &other, &json!({}), &ends);
    one_after_the_other(&one, &other, &wrong, &ends);
    assert_eq!(ends.0.each_ref().map(Cell::get), [1, 1, 1]);
    let config = ProptestConfig {
        cases: 64,
        failure_persistence: None,
        max_shrink_time: 10_000,
        ..ProptestConfig::default()
    };
    let run = TestRunner::new(config).run(&(files(), files(), others()), |(one, other, others)| {
        one_after_the_other(&one, &other, &others, &ends);
        Ok(())
    });
    run.unwrap();
}
