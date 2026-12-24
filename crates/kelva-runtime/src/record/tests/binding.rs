//! That a binding stays as it was saved, whatever it says, and what is refused.

mod altered;
mod any;

use std::ops::RangeInclusive;

use kelva_base::id::EquipmentId;
use kelva_points::point::{PointUnit, Scale, Unit};
use kelva_points::text::FieldText;

use super::*;
use crate::binding::{InputBinding, OutOfService};
use crate::record::binding::{
    BindingContent, BindingRevision, ChosenInput, MAX_INPUTS, NotABinding, Previous, binding,
    newest_binding, save,
};

const PERSON: &str = "Ada Example";

fn person(number: u8, name: &str) -> Author {
    Author::Person {
        id: id(number),
        name: Name::new(name).unwrap(),
    }
}

fn node_file(content: &[u8]) -> Author {
    Author::NodeFile(Digest::of(content))
}

fn equipment() -> EquipmentId {
    id(5)
}

/// An input that demands nothing, from the node file.
fn plain(input: &str, point: u8) -> ChosenInput {
    ChosenInput {
        binding: InputBinding {
            input: input.to_owned(),
            point: id(point),
            unit: None,
            max_age: None,
            range: None,
            device_fault: DeviceFault::Hold,
            out_of_service: OutOfService::Pass,
        },
        chosen_by: node_file(b"a node file"),
    }
}

/// An input that says everything that one can say, which a person chose.
fn full(input: &str, point: u8) -> ChosenInput {
    ChosenInput {
        binding: InputBinding {
            input: input.to_owned(),
            point: id(point),
            unit: Some(PointUnit {
                unit: Unit::DegreesCelsius,
                scale: Scale::Difference,
            }),
            max_age: Some(Duration::from_nanos(1)),
            range: Some(-0.0..=f64::MAX),
            device_fault: DeviceFault::Pass {
                reason: FieldText::new("It judges the sensor"),
                approved_by: person(2, PERSON),
            },
            out_of_service: OutOfService::Hold,
        },
        chosen_by: person(3, "Grace Example"),
    }
}

fn content_of(inputs: impl IntoIterator<Item = ChosenInput>) -> BindingContent {
    BindingContent::new(MADE.key(), equipment(), inputs).unwrap()
}

/// One with both.
fn content() -> BindingContent {
    content_of([plain("uSta", 1), full("TSup", 2)])
}

impl Node {
    fn saves(&mut self, content: &BindingContent, by: &Author, fresh: u8) -> Result<(), Refused> {
        self.saves_after(Previous::Known, content, by, fresh)
    }

    fn saves_after(
        &mut self,
        previous: Previous,
        content: &BindingContent,
        by: &Author,
        fresh: u8,
    ) -> Result<(), Refused> {
        let who = self.by();
        self.changes(|change| save(change, id(fresh), content, by, previous, &who))
    }

    fn binding(&mut self, number: u8) -> Result<Option<BindingRevision>, Unreadable> {
        self.read(|moment| binding(moment, id(number)))
    }

    fn newest(&mut self) -> Result<Option<BindingRevision>, Unreadable> {
        self.read(newest_binding)
    }
}

#[test]
fn a_binding_is_as_it_was_saved_also_after_a_restart_and_has_an_entry() {
    let mut node = Node::with_a_program();
    assert_eq!(node.newest(), Ok(None));
    assert_eq!(node.binding(1), Ok(None));
    let file = node_file(b"the whole file");
    node.saves(&content(), &file, 1).unwrap();
    node.clock.advance(Duration::from_micros(7));
    node.saves(&content(), &person(2, PERSON), 2).unwrap();

    let mut node = node.restarted();
    let revision = |number, saved_by, saved_utc_us| BindingRevision {
        id: id(number),
        content: content(),
        saved_by,
        saved_utc_us,
    };
    let by_a_person = revision(2, person(2, PERSON), START + 7);
    assert_eq!(node.binding(1), Ok(Some(revision(1, file, START))));
    assert_eq!(node.binding(2), Ok(Some(by_a_person.clone())));
    let shown = format!("{by_a_person:?}");
    assert!(
        !shown.contains("Ada") && !shown.contains("Grace"),
        "{shown}"
    );
    assert_eq!(node.newest(), Ok(Some(by_a_person)));
    let inputs = content();
    let names = inputs.inputs().iter().map(|it| &*it.binding.input);
    assert_eq!(names.collect::<Vec<_>>(), ["TSup", "uSta"]);

    let entries = node.entries().split_off(1);
    let whole = Digest::of(b"the whole file").to_string();
    for ((number, node_file), (head, body)) in [(1, json!(whole)), (2, json!(null))]
        .into_iter()
        .zip(&entries)
    {
        let binding = id::<kelva_base::id::kind::Binding>(number).to_string();
        assert_eq!((&*head[0], &head[2]), ("runtime.binding.stored", &binding));
        assert_eq!(head[3], "applied");
        assert_eq!(body["node_file"], node_file);
        assert_eq!(body["previous_unreadable"], false);
        assert_eq!(body["program_key"], MADE.key().to_string());
        assert_eq!(body["equipment"], equipment().to_string());
    }
    // The two differ in who saved them and when.
    assert_ne!(entries[0].1["digest"], entries[1].1["digest"]);
    // Whoever looks for the program or the equipment finds the entries too.
    let reader = Connection::open(node.folder.file()).unwrap();
    for subject in [program_id(1), equipment().to_string()] {
        let sql = "SELECT count(*) FROM base_journal_subject WHERE subject = ?";
        let count: i64 = reader.query_row(sql, [subject], |row| row.get(0)).unwrap();
        assert_eq!(count, 2);
    }
}

#[test]
fn the_newest_binding_is_the_last_one_whatever_its_id_and_the_clock_say() {
    let mut node = Node::with_a_program();
    let file = node_file(b"a node file");
    let first = content_of([plain("uSta", 1)]);
    node.saves(&first, &file, 9).unwrap();
    let hour_ago = node.clock.clock().now().civil() - Duration::from_secs(3600);
    node.clock.set_civil(hour_ago);
    node.saves(&content(), &file, 3).unwrap();
    assert_eq!(node.newest().unwrap().unwrap().id, id(3));
    // To go back to what the first one says is a third binding.
    node.saves(&first, &file, 1).unwrap();
    let mut node = node.restarted();
    let newest = node.newest().unwrap().unwrap();
    assert_eq!((newest.id, newest.content), (id(1), first));
    assert_eq!(node.binding(3).unwrap().unwrap().content, content());
}

#[test]
fn nothing_is_saved_over_a_binding_or_for_a_program_that_is_not_there() {
    let mut node = Node::with_a_program();
    let file = node_file(b"a node file");
    node.saves(&content(), &file, 1).unwrap();
    let nowhere = ProgramKey::of(b"{}");
    let unknown = BindingContent::new(nowhere, equipment(), [plain("uSta", 1)]).unwrap();
    let taken = Refused::IdTaken(id::<kelva_base::id::kind::Binding>(1).into());
    let other = content_of([plain("uSta", 4)]);
    for (content, fresh, why) in [
        (&content(), 1, &taken),
        (&other, 1, &taken),
        (&unknown, 2, &Refused::NoRevision(nowhere)),
    ] {
        assert_eq!(node.saves(content, &file, fresh).as_ref(), Err(why));
        let [.., bindings, inputs] = SHAPES;
        let rows = node.rows_of([bindings, inputs]);
        assert_eq!((rows, node.entries().len()), ([1, 2], 2));
        assert_eq!(
            node.newest().unwrap().unwrap().content,
            super::binding::content()
        );
    }
}

#[test]
fn what_cannot_be_stored_as_it_is_is_no_binding() {
    let with = |sets: fn(&mut InputBinding)| {
        let mut input = full("TSup", 2);
        sets(&mut input.binding);
        BindingContent::new(MADE.key(), equipment(), [input])
    };
    let name = || "TSup".to_owned();
    let pass = |reason: &str| DeviceFault::Pass {
        reason: FieldText::new(reason),
        approved_by: node_file(b"a node file"),
    };
    for (content, why) in [
        (with(|it| it.input.clear()), NotABinding::Name),
        (with(|it| it.input = "i".repeat(257)), NotABinding::Name),
        (with(|it| it.input = "T\u{202e}".into()), NotABinding::Name),
        (
            with(|it| it.max_age = Some(Duration::ZERO)),
            NotABinding::MaxAge(name()),
        ),
        (
            with(|it| it.max_age = Some(Duration::MAX)),
            NotABinding::MaxAge(name()),
        ),
        (
            with(|it| it.range = Some(1.0..=0.0)),
            NotABinding::Range(name()),
        ),
        (
            with(|it| it.range = Some(f64::NAN..=0.0)),
            NotABinding::Range(name()),
        ),
        (
            with(|it| it.range = Some(0.0..=f64::INFINITY)),
            NotABinding::Range(name()),
        ),
        (content_twice(), NotABinding::BoundTwice(name())),
        (too_many(), NotABinding::TooManyInputs),
    ] {
        assert_eq!(content, Err(why.clone()));
        let text = why.to_string();
        let names_it = matches!(why, NotABinding::Name | NotABinding::TooManyInputs);
        assert!(names_it || text.contains("TSup"), "{text}");
    }
    for reason in ["", " ", "-", "\u{fffd}", &"r".repeat(257)] {
        let mut input = plain("TSup", 2);
        input.binding.device_fault = pass(reason);
        let refused = BindingContent::new(MADE.key(), equipment(), [input]);
        assert_eq!(refused, Err(NotABinding::Reason(name())), "{reason:?}");
    }
    let most = (0..MAX_INPUTS).map(|number| plain(&format!("u{number}"), 1));
    let most = content_of(most);
    let mut node = Node::with_a_program();
    node.saves(&most, &node_file(b"a node file"), 1).unwrap();
    assert_eq!(node.newest().unwrap().unwrap().content, most);
}

fn content_twice() -> Result<BindingContent, NotABinding> {
    let inputs = [plain("TSup", 1), plain("uSta", 1), full("TSup", 2)];
    BindingContent::new(MADE.key(), equipment(), inputs)
}

fn too_many() -> Result<BindingContent, NotABinding> {
    // It stops after the first one too many, so the list may have no end.
    let inputs = (0..).map(|number: u64| plain(&format!("u{number}"), 1));
    BindingContent::new(MADE.key(), equipment(), inputs)
}

/// Also for whoever writes into the file with another program, as long as the rules of the table hold.
#[test]
fn the_tables_take_no_id_twice_and_no_pass_without_a_reason_and_one_approver() {
    let mut node = Node::with_a_program();
    node.saves(&content(), &node_file(b"a node file"), 1)
        .unwrap();
    let other = Connection::open(node.folder.file()).unwrap();
    let is_taken = |set: &str| {
        let sql = format!("UPDATE runtime_binding_input SET {set} WHERE input = 'TSup'");
        other.execute(&sql, []).is_ok()
    };
    for refused in [
        "fault_reason = NULL",
        "fault_reason = ''",
        "fault_reason = '  '",
        "fault_approved_by = NULL",
        "fault_approved_by_name = NULL",
        "fault_approved_by = NULL, fault_approved_by_name = NULL",
        "fault_approved_by_file = zeroblob(32)",
        "device_fault = 'hold'",
        "chosen_by = NULL, chosen_by_name = NULL",
        "chosen_by_file = zeroblob(32)",
        "unit = NULL",
        "range_low = NULL",
        "max_age_ns = 0",
    ] {
        assert!(!is_taken(refused), "{refused}");
    }
    assert!(is_taken("fault_reason = 'Another one'"));
    let columns = "program_key, equipment, saved_utc_us, saved_by_file, digest";
    let second = |id: &str| {
        let head = format!("INSERT INTO runtime_binding (id, {columns})");
        let sql = format!("{head} SELECT {id}, {columns} FROM runtime_binding LIMIT 1");
        other.execute(&sql, []).is_ok()
    };
    assert!(!second("id"));
    assert!(second("'x'"));
}

#[test]
fn only_what_somebody_decided_anew_makes_two_contents_differ() {
    let same = |one: &ChosenInput, other: &ChosenInput| {
        let [one, other] = [one, other].map(|input| content_of([input.clone()]));
        assert_eq!(one.is_same_as(&other), other.is_same_as(&one));
        one.is_same_as(&other)
    };
    let changed = |does: &dyn Fn(&mut ChosenInput)| {
        let mut input = full("TSup", 2);
        does(&mut input);
        input
    };
    let approved = |reason: &str, approved_by| DeviceFault::Pass {
        reason: FieldText::new(reason),
        approved_by,
    };
    let base = changed(&|_| {});
    let range = |range: RangeInclusive<f64>| changed(&|it| it.binding.range = Some(range.clone()));
    let reason = "It judges the sensor";
    let fault = |fault: DeviceFault| changed(&|it| it.binding.device_fault = fault.clone());
    let chosen = |by: Author| changed(&|it| it.chosen_by = by.clone());
    let file = |content: &[u8]| node_file(content);
    for other in [
        changed(&|it| it.binding.input.push('2')),
        changed(&|it| it.binding.point = id(3)),
        changed(&|it| it.binding.unit = None),
        changed(&|it| {
            it.binding.unit = Some(PointUnit {
                unit: Unit::DegreesCelsius,
                scale: Scale::Absolute,
            });
        }),
        changed(&|it| it.binding.max_age = None),
        changed(&|it| it.binding.max_age = Some(Duration::from_nanos(2))),
        changed(&|it| it.binding.range = None),
        range(0.0..=f64::MAX),
        range(-0.0..=f64::MAX.next_down()),
        fault(DeviceFault::Hold),
        fault(approved("It judges the sensor.", person(2, PERSON))),
        fault(approved(reason, person(3, PERSON))),
        fault(approved(reason, file(b"a node file"))),
        changed(&|it| it.binding.out_of_service = OutOfService::Pass),
        chosen(person(4, "Grace Example")),
        chosen(file(b"a node file")),
    ] {
        assert!(!same(&base, &other), "{other:?}");
    }
    let renamed = changed(&|it| {
        it.chosen_by = person(3, "Grace Other");
        it.binding.device_fault = approved(reason, person(2, "Ada Other"));
    });
    assert!(same(&base, &renamed));
    let of_file = |content: &[u8]| {
        let mut input = fault(approved(reason, node_file(content)));
        input.chosen_by = node_file(content);
        input
    };
    assert!(same(&of_file(b"one"), &of_file(b"another")));

    let input = || [base.clone()];
    let content = content_of(input());
    for (program, equipment, inputs) in [
        (ProgramKey::of(b"{}"), equipment(), input().to_vec()),
        (MADE.key(), id(6), input().to_vec()),
        (MADE.key(), equipment(), vec![]),
        (
            MADE.key(),
            equipment(),
            vec![base.clone(), plain("uSta", 1)],
        ),
    ] {
        let other = BindingContent::new(program, equipment, inputs).unwrap();
        assert!(!content.is_same_as(&other), "{other:?}");
    }
    // The order in which somebody names the inputs says nothing.
    let turned = content_of([plain("uSta", 1), base.clone()]);
    assert!(content_of([base, plain("uSta", 1)]).is_same_as(&turned));
}
