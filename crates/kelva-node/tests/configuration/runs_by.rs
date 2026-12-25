//! What the parts of a node run by when it comes from the head: the same as from the file that the head was published from.

use kelva_base::digest::Digest;
use kelva_base::id::kind;
use kelva_base::store::StoreError;
use kelva_base::time_zone::TimeZone;
use kelva_model::record::{FAULT_RULE, RULE_INPUT, Record};
use kelva_model::rows::RowId;
use kelva_node::configuration::{binding_basis, rows_of, time_zone_row};
use kelva_node::head::{NoHead, NobodySays, RunsBy, tell_who_decided};
use kelva_points::table::Intake;
use kelva_runtime::author::Author;
use kelva_runtime::binding::DeviceFault;
use kelva_runtime::record::binding::ChosenInput;
use kelva_runtime::snapshot::InstanceName;
use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use serde_json::{Value, json};

use crate::fixture::{COMMAND, RULE, STATUS, accepted, edit, good, id};
use crate::no_head::{AGAIN, says};
use crate::random_sites::files;
use crate::starts::Starts;
use crate::telling::Log;

/// The good file, of which the status passes a fault too, for this reason.
fn passes(reason: &str) -> String {
    let status = "[[rule.inputs]] # of status";
    let passes = format!("{status}\ndevice_fault = \"pass\"\ndevice_fault_reason = \"{reason}\"");
    edit(&good(), status, &passes)
}

fn row(record: Record, key: String) -> RowId {
    let record = record.name().to_owned();
    RowId { record, key }
}

fn input_row(input: &str) -> RowId {
    row(RULE_INPUT, format!("{RULE}/{input}"))
}

/// The input with this name.
fn input<'a>(runs_by: &'a RunsBy, name: &str) -> &'a ChosenInput {
    let mut inputs = runs_by.inputs().iter();
    inputs.find(|it| it.binding.input == name).unwrap()
}

/// What the resume of the rule goes by.
fn instance(runs_by: &RunsBy, starts: &Starts) -> InstanceName {
    let points = runs_by.points().iter().map(|it| it.point.clone());
    let intake = Intake::new(points, starts.clock.clock(), 1).unwrap();
    let inputs = runs_by.inputs().iter().map(|it| it.binding.clone());
    let bound = runs_by.rule().bind(inputs, &intake.latest_values());
    let bound = bound
        .unwrap()
        .with_basis(|point| binding_basis(runs_by.rows(), point));
    InstanceName::of(&bound, runs_by.equipment())
}

/// Asserts that every part gets the same from both, but for the time zone and who has decided something. What is in the
/// order of the file in the one is in that of the rows in the other, and nothing goes by either.
#[track_caller]
fn assert_the_same_parts(of_the_head: &RunsBy, of_the_file: &RunsBy, starts: &Starts) {
    let points = |runs_by: &RunsBy| {
        let mut points = runs_by.points().to_vec();
        points.sort_by_key(|it| it.point.id);
        points
    };
    let inputs = |runs_by: &RunsBy| {
        let mut inputs: Vec<_> = runs_by
            .inputs()
            .iter()
            .map(|it| it.binding.clone())
            .collect();
        for it in &mut inputs {
            if let DeviceFault::Pass { approved_by, .. } = &mut it.device_fault {
                *approved_by = Author::NodeFile(Digest::of(b"whoever it was"));
            }
        }
        inputs.sort_by(|one, other| one.input.cmp(&other.input));
        inputs
    };
    let [head, file] = [of_the_head, of_the_file];
    assert_eq!(head.port(), file.port());
    assert_eq!(head.network(), file.network());
    assert_eq!(points(head), points(file));
    assert_eq!(head.rule().id(), file.rule().id());
    assert_eq!(head.rule().identity(), file.rule().identity());
    assert_eq!(head.equipment(), file.equipment());
    assert_eq!(inputs(head), inputs(file));
    for it in head.points() {
        let [one, other] = [head, file].map(|side| binding_basis(side.rows(), it.point.id));
        assert!(one.is_some() && one == other);
    }
    // The state of the rule is taken up under this name.
    assert_eq!(instance(head, starts), instance(file, starts));
}

/// Two starts one after the other, each with a file of its own, on a store that has no binding. Each input is decided by the
/// file that has changed its row last, and the whole by the newest of those.
async fn assert_run_by_the_head(first: &str, second: &str) {
    let [first, second] = [first, second].map(accepted);
    let starts = Starts::new();
    let (runs_by, _) = starts.runs_by(&first).await.unwrap();
    let of_the_file = RunsBy::of_the_file(&first).unwrap();
    assert_the_same_parts(&runs_by, &of_the_file, &starts);
    assert_eq!(runs_by.rows(), of_the_file.rows());
    assert_same_zone(runs_by.zone(), of_the_file.zone());

    let (runs_by, _) = starts.runs_by(&second).await.unwrap();
    let of_the_file = RunsBy::of_the_file(&second).unwrap();
    assert_the_same_parts(&runs_by, &of_the_file, &starts);
    // A file that names no zone leaves the one that is there.
    let of_the_zone = [&second, &first]
        .into_iter()
        .find(|it| it.site().time_zone().is_some());
    let of_the_zone = of_the_zone.unwrap_or(&second);
    assert_same_zone(runs_by.zone(), of_the_zone.zone_of_the_check());

    let [was, is] = [&first, &second].map(|it| rows_of(it.site()).unwrap());
    let decided = |row: &RowId| match was.get(row) == is.get(row) {
        true => first.file(),
        false => second.file(),
    };
    let mut newest = decided(&row(FAULT_RULE, RULE.to_owned()));
    for it in runs_by.inputs() {
        let file = decided(&input_row(&it.binding.input));
        if file == second.file() {
            newest = file;
        }
        assert_decided_by(it, file);
    }
    assert_eq!(runs_by.saved_by(), newest);
}

/// With the zone data and the rules, which nothing but the debug form shows.
#[track_caller]
fn assert_same_zone(one: &TimeZone, other: &TimeZone) {
    assert_eq!(format!("{one:?}"), format!("{other:?}"));
}

/// Asserts that this node file has chosen the point of an input, and has approved its pass if it has one.
#[track_caller]
fn assert_decided_by(it: &ChosenInput, file: Digest) {
    let file = Author::NodeFile(file);
    assert_eq!(it.chosen_by, file);
    if let DeviceFault::Pass { approved_by, .. } = &it.binding.device_fault {
        assert_eq!(*approved_by, file);
    }
}

#[test]
fn a_node_that_runs_by_the_head_runs_what_the_file_says_for_every_site_that_a_file_can_say() {
    let run = |first: &str, second: &str| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build();
        runtime
            .unwrap()
            .block_on(assert_run_by_the_head(first, second));
    };
    let (one, other) = (good(), passes("Known"));
    run(&one, &one);
    run(&one, &other);
    run(&other, &one);
    let config = ProptestConfig {
        cases: 32,
        failure_persistence: None,
        max_shrink_time: 10_000,
        ..ProptestConfig::default()
    };
    let run = TestRunner::new(config).run(&(files(), files()), |(one, other)| {
        run(&one, &other);
        Ok(())
    });
    run.unwrap();
}

/// Until a start publishes the file, there is no other way to a site to run by.
#[test]
fn a_node_that_runs_by_the_file_gives_every_part_what_the_file_says_and_the_file_has_decided_it() {
    let file = accepted(&passes("Known"));
    let (runs_by, site) = (RunsBy::of_the_file(&file).unwrap(), file.site());
    assert_eq!(runs_by.points(), site.points());
    let inputs = runs_by.inputs().iter().map(|it| it.binding.clone());
    assert_eq!(inputs.collect::<Vec<_>>(), site.inputs());
    assert_eq!(*runs_by.rows(), rows_of(site).unwrap());
    assert_eq!(
        (runs_by.port(), runs_by.network()),
        (site.port(), site.network())
    );
    assert_same_zone(runs_by.zone(), file.zone_of_the_check());
    assert_eq!(runs_by.saved_by(), file.file());
    assert_decided_by(input(&runs_by, COMMAND), file.file());
    assert_decided_by(input(&runs_by, STATUS), file.file());
}

/// A digest that is written in another way would have every site lose the state of its rule with an update. So a red test
/// here is a question to whoever changed it, and not a digest to put right.
#[test]
fn what_a_point_is_bound_to_has_the_digest_that_the_stores_of_the_sites_have() {
    let runs_by = RunsBy::of_the_file(&accepted(&good())).unwrap();
    let basis = binding_basis(runs_by.rows(), id(2)).unwrap();
    assert_eq!(
        basis.to_string(),
        "e778d1e244b49ec50cbc9cab15b8d291b827611389dc8cc9518f5d82d3716b47"
    );
}

/// Only a new binding needs to know who has decided it, so most starts ask nothing. The files of before stay in the record.
#[tokio::test]
async fn only_a_start_with_a_new_binding_asks_who_has_decided_it_and_the_record_keeps_the_files_of_before()
 {
    let first = accepted(&good());
    let starts = Starts::new();
    let (runs_by, decided) = starts.runs_by(&first).await.unwrap();
    // The rule and two inputs.
    assert_eq!(decided.unwrap().unwrap().len(), 3);
    assert!(starts.stores_the_binding_of(&runs_by));

    let another_name = accepted(&edit(&good(), "Operating mode", "Mode"));
    for file in [&first, &another_name] {
        let (runs_by, decided) = starts.runs_by(file).await.unwrap();
        assert_eq!(decided.unwrap(), None);
        assert_eq!(runs_by.saved_by(), first.file());
        for it in runs_by.inputs() {
            assert_decided_by(it, first.file());
        }
        assert!(!starts.stores_the_binding_of(&runs_by));
    }

    let edited = accepted(&passes("Known"));
    for is_stored in [false, true] {
        let (runs_by, decided) = starts.runs_by(&edited).await.unwrap();
        let passes = |it: &ChosenInput| matches!(it.binding.device_fault, DeviceFault::Pass { .. });
        assert!(runs_by.inputs().iter().all(passes));
        assert_eq!(decided.unwrap().is_none(), is_stored);
        assert_decided_by(input(&runs_by, COMMAND), first.file());
        assert_decided_by(input(&runs_by, STATUS), edited.file());
        assert_eq!(runs_by.saved_by(), edited.file());
        assert_eq!(starts.stores_the_binding_of(&runs_by), !is_stored);
    }

    // The one of the good file is a new one again, and nobody can read the one before it.
    starts.by_hand("UPDATE runtime_binding SET equipment = 'x' WHERE number = 2");
    let (runs_by, decided) = starts.runs_by(&first).await.unwrap();
    assert!(decided.unwrap().is_some());
    assert!(starts.stores_the_binding_of(&runs_by));
}

/// Whoever it was, the file of this start says the same. So the node runs, and the log says whose name is missing in the
/// record and why, without that name.
#[tokio::test]
async fn an_input_that_somebody_else_has_decided_or_nobody_knows_who_gets_the_file_of_this_start() {
    let first = accepted(&good());
    let mut starts = Starts::after(&first).await;
    let edited = accepted(&passes("Asked for by Ada Example"));
    let status = input_row(STATUS);
    let theirs = rows_of(edited.site()).unwrap()[&status].clone();
    starts
        .store
        .publish_as_a_person(&status, &Value::Object(theirs));
    let says = |rows: &str, why: &str| {
        format!(
            "WARN the store gets the node file of this start as the one that has decided what feeds the fault rule; the rule \
             runs by it all the same, so nobody has to do anything {rows}why={why:?}"
        )
    };
    let somebody_else = says(
        "rows=1 ",
        "somebody else has, and the node file says the same",
    );
    let log = Log::new();
    let (runs_by, decided) = starts.runs_by(&edited).await.unwrap();
    assert_decided_by(input(&runs_by, COMMAND), first.file());
    assert_decided_by(input(&runs_by, STATUS), edited.file());
    assert_eq!(runs_by.saved_by(), edited.file());
    assert_eq!(log.lines(), [""; 0]);
    tell_who_decided(&decided);
    assert_eq!(log.lines(), std::slice::from_ref(&somebody_else));

    // Nobody can say now who has published the first revision.
    starts.by_hand("UPDATE base_journal SET at_utc_us = 1 WHERE sequence = (SELECT min(sequence) FROM base_journal WHERE kind = 'model.revision.published')");
    let log = Log::new();
    let (runs_by, decided) = starts.runs_by(&edited).await.unwrap();
    for name in [COMMAND, STATUS] {
        assert_decided_by(input(&runs_by, name), edited.file());
    }
    tell_who_decided(&decided);
    let altered = "nobody can say who has, because what the store has of that change was altered, or it was too many changes ago";
    assert_eq!(log.lines(), [somebody_else, says("rows=2 ", altered)]);

    for (why, says_why) in [
        (
            NobodySays::TookTooLong,
            "it takes longer than 10 s to look for it in the site revisions",
        ),
        (
            NobodySays::Store(StoreError::Busy),
            &StoreError::Busy.to_string(),
        ),
        (NobodySays::Failed, "the node failed while it looked for it"),
    ] {
        let log = Log::new();
        let said = starts.said_by_the_head(&edited).await.unwrap();
        let nobody = Err(why);
        let runs_by = said.by(&nobody);
        assert_eq!(runs_by.saved_by(), edited.file());
        assert_decided_by(input(&runs_by, COMMAND), edited.file());
        assert_decided_by(input(&runs_by, STATUS), edited.file());
        tell_who_decided(&nobody);
        assert_eq!(
            log.lines(),
            [says("", &format!("nobody can say who has: {says_why}"))]
        );
    }
}

/// The whole of a binding is saved by the file that has changed any row of it last, so by one that changes no input too.
#[tokio::test]
async fn a_file_that_changes_nothing_but_the_equipment_of_the_rule_saves_the_binding_and_has_chosen_no_input()
 {
    let [first, other] = [1, 2].map(|number| id::<kind::Equipment>(number).to_string());
    let first = (accepted(&good()), first);
    let edited = accepted(&edit(&good(), &first.1, &other));
    let starts = Starts::after(&first.0).await;
    let (runs_by, _) = starts.runs_by(&edited).await.unwrap();
    assert_eq!(runs_by.equipment().to_string(), other);
    assert_eq!(runs_by.saved_by(), edited.file());
    for it in runs_by.inputs() {
        assert_decided_by(it, first.0.file());
    }
}

/// Whatever somebody else changes after this start has worked out the site, also where nothing runs by it. A row can be gone,
/// or all of them.
#[tokio::test]
async fn a_node_never_runs_by_a_head_that_is_another_one_than_was_worked_out_or_cannot_be_read() {
    let file = accepted(&good());
    let night = row(kelva_model::record::ROLE, "night".to_owned());
    let theirs = [
        (time_zone_row(), json!({ "value": "Asia/Tokyo" })),
        (night, json!({ "rights": ["read"] })),
        (time_zone_row(), Value::Null),
    ];
    for (row, after) in theirs {
        let mut starts = Starts::after(&file).await;
        let wanted = starts.wanted(&file).await.unwrap();
        starts.store.publish_as_a_person(&row, &after);
        let refused = starts.reads(&file, wanted).unwrap_err();
        assert!(matches!(refused, NoHead::NotTheSame), "{refused}");
        let begins = "somebody else has changed the site configuration in the store while the node started, so ";
        says(&refused, begins, AGAIN);
        if let Some(theirs) = after.as_object() {
            let (runs_by, _) = starts.runs_by(&file).await.unwrap();
            assert_eq!(runs_by.rows()[&row], *theirs);
        }
    }

    let starts = Starts::after(&file).await;
    let wanted = starts.wanted(&file).await.unwrap();
    assert!(wanted.difference.rows().is_empty());
    let refused = Starts::new().reads(&file, wanted).unwrap_err();
    assert!(matches!(refused, NoHead::NotTheSame), "{refused}");

    let wanted = starts.wanted(&file).await.unwrap();
    starts.by_hand("UPDATE model_section_document SET document = document || ' '");
    let refused = starts.reads(&file, wanted).unwrap_err();
    assert!(matches!(refused, NoHead::NotRead(_)), "{refused}");
}

#[tokio::test]
async fn the_debug_form_of_what_a_node_runs_by_has_no_name_no_reason_and_no_path() {
    let person = "Ada Example";
    let text = edit(&passes(person), "Operating mode", person);
    let file = accepted(&text);
    let starts = Starts::after(&file).await;
    let said = starts.said_by_the_head(&file).await.unwrap();
    let point = id::<kind::Point>(1).to_string();
    let forms = [
        format!("{said:?}"),
        format!("{:?}", RunsBy::of_the_file(&file).unwrap()),
    ];
    for shown in forms {
        assert!(
            !shown.contains(person) && !shown.contains("node.db"),
            "{shown}"
        );
        for part in [
            &*point,
            STATUS,
            RULE,
            "America/Chicago",
            &file.file().to_string(),
        ] {
            assert!(shown.contains(part), "{part}: {shown}");
        }
    }
}
