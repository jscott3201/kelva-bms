//! That a binding stays as it was saved, whatever it says, and what is refused.

mod altered;
mod any;

use std::ops::RangeInclusive;

use kelva_base::id::EquipmentId;
use kelva_base::store::open_to_read;
use kelva_points::point::{Conversion, PointUnit, Unit};
use kelva_points::text::FieldText;

use super::*;
use crate::binding::{InputBinding, NotConvertible, OutOfService};
use crate::record::binding::{
    BindingContent, BindingRevision, ChosenInput, Found, InForce, MAX_INPUTS, Newest, NotABinding,
    binding, save_if_new,
};
use crate::tests::made_up_rule::{difference, reading};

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
            point_unit: None,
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
            point_unit: Some(difference(Unit::DegreesFahrenheit)),
            unit: Some(difference(Unit::DegreesCelsius)),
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

/// What [`save_if_new`] says of a binding that it has saved.
fn saved(number: u8) -> InForce {
    InForce {
        id: id(number),
        is_new: true,
    }
}

impl Node {
    /// The first half of what a start does.
    fn reads_newest(&self) -> Newest {
        Newest::read(&open_to_read(&self.folder.file(), "runtime", &SHAPES).unwrap())
    }

    /// The second half.
    fn saves_after(
        &mut self,
        newest: Newest,
        content: &BindingContent,
        by: &Author,
        fresh: u8,
    ) -> Result<InForce, Refused> {
        let mut who = self.by();
        let file = match by.clone() {
            Author::NodeFile(file) => Some(file),
            Author::Person { id, name } => {
                who.actor = Who::Person { id, name }.into();
                None
            }
        };
        self.changes(|change| save_if_new(change, newest, content, file, id(fresh), &who))
    }

    /// How many bindings there are, and how many inputs of them.
    fn bindings(&self) -> [i64; 2] {
        let [.., bindings, inputs] = SHAPES;
        self.rows_of([bindings, inputs])
    }

    /// Both.
    fn saves(
        &mut self,
        content: &BindingContent,
        by: &Author,
        fresh: u8,
    ) -> Result<InForce, Refused> {
        self.saves_after(self.reads_newest(), content, by, fresh)
    }

    fn binding(&mut self, number: u8) -> Result<Option<BindingRevision>, Unreadable> {
        self.read(|moment| binding(moment, id(number)))
    }

    fn newest(&self) -> Result<Option<BindingRevision>, Unreadable> {
        match self.reads_newest().found() {
            Found::Nothing => Ok(None),
            Found::This(binding) => Ok(Some((**binding).clone())),
            Found::Unreadable(why) => Err(why.clone()),
        }
    }
}

#[test]
fn a_binding_is_as_it_was_saved_also_after_a_restart_and_has_an_entry() {
    let mut node = Node::with_a_program();
    assert_eq!(node.newest(), Ok(None));
    assert_eq!(node.binding(1), Ok(None));
    let file = node_file(b"the whole file");
    assert_eq!(node.saves(&content(), &file, 1), Ok(saved(1)));
    node.clock.advance(Duration::from_micros(7));
    let other = content_of([full("TSup", 2)]);
    assert_eq!(node.saves(&other, &person(2, PERSON), 2), Ok(saved(2)));

    let mut node = node.restarted();
    let revision = |number, content, saved_by, saved_utc_us| BindingRevision {
        id: id(number),
        content,
        saved_by,
        saved_utc_us,
    };
    let by_a_person = revision(2, other, person(2, PERSON), START + 7);
    let by_the_file = revision(1, content(), file, START);
    assert_eq!(node.binding(1), Ok(Some(by_the_file)));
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
    let [service, person] = [
        id::<kelva_base::id::kind::Service>(9).to_string(),
        id::<kelva_base::id::kind::Person>(2).to_string(),
    ];
    let expected = [(1, service, json!(whole)), (2, person, json!(null))];
    assert_eq!(entries.len(), expected.len());
    for ((number, actor, node_file), (head, body)) in expected.into_iter().zip(&entries) {
        let kind = "runtime.binding.stored".to_owned();
        let expected = [kind, actor, binding_id(number), "applied".to_owned()];
        assert_eq!(head, &expected);
        assert_eq!(body["node_file"], node_file);
        assert_eq!(body["previous_unreadable"], false);
        assert_eq!(body["program_key"], MADE.key().to_string());
        assert_eq!(body["equipment"], equipment().to_string());
    }
    // Whoever looks for the program or the equipment finds the entries too.
    let reader = Connection::open(node.folder.file()).unwrap();
    for subject in [program_id(1), equipment().to_string()] {
        let sql = "SELECT count(*) FROM base_journal_subject WHERE subject = ?";
        let count: i64 = reader.query_row(sql, [subject], |row| row.get(0)).unwrap();
        assert_eq!(count, 2);
    }
}

/// Whoever starts the node with the file as it was, or saves what is there, gets the binding that is there.
#[test]
fn what_the_newest_binding_says_already_is_not_saved_again() {
    let mut node = Node::with_a_program();
    let (one, other) = (node_file(b"one"), node_file(b"another"));
    node.saves(&content(), &one, 1).unwrap();
    let mut node = node.restarted();
    let same = InForce {
        id: id(1),
        is_new: false,
    };
    for by in [&one, &other, &person(2, PERSON)] {
        assert_eq!(node.saves(&content(), by, 2), Ok(same));
    }
    assert_eq!(node.newest().unwrap().unwrap().saved_by, one);
    assert_eq!((node.bindings(), node.entries().len()), ([1, 2], 2));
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
fn nothing_is_saved_over_a_binding_or_for_a_program_that_is_not_there_or_by_nobody() {
    let mut node = Node::with_a_program();
    let file = node_file(b"a node file");
    let [before, just_before] = [node.reads_newest(), node.reads_newest()];
    node.saves(&content(), &file, 1).unwrap();
    let nowhere = ProgramKey::of(b"{}");
    let unknown = BindingContent::new(nowhere, equipment(), [plain("uSta", 1)]).unwrap();
    let taken = Refused::IdTaken(id::<kelva_base::id::kind::Binding>(1).into());
    let other = content_of([plain("uSta", 4)]);
    for (newest, content, fresh, why) in [
        (node.reads_newest(), &other, 1, taken),
        (
            node.reads_newest(),
            &unknown,
            2,
            Refused::NoRevision(nowhere),
        ),
        // Somebody has saved one in between, and it does not matter which.
        (before, &other, 2, Refused::NotTheNewest),
        (
            just_before,
            &super::binding::content(),
            2,
            Refused::NotTheNewest,
        ),
    ] {
        let refused = node.saves_after(newest, content, &file, fresh);
        assert_eq!(refused, Err(why));
    }
    let (by_node, digest) = (node.by(), Digest::of(b"a node file"));
    let actor = |who: Who| By {
        actor: who.into(),
        ..by_node.clone()
    };
    let (id, name) = (id(2), Name::new(PERSON).unwrap());
    for (by, file) in [
        (actor(Who::Person { id, name }), Some(digest)),
        (actor(Who::AtTheDevice), Some(digest)),
        (actor(Who::AtTheDevice), None),
        (by_node.clone(), None),
    ] {
        let (newest, fresh) = (node.reads_newest(), super::id(2));
        let refused = node.changes(|change| save_if_new(change, newest, &other, file, fresh, &by));
        assert_eq!(refused, Err(Refused::NoAuthor));
    }
    assert_eq!((node.bindings(), node.entries().len()), ([1, 2], 2));
    assert_eq!(node.newest().unwrap().unwrap().content, content());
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
    let [celsius, fahrenheit] = [Unit::DegreesCelsius, Unit::DegreesFahrenheit].map(reading);
    let between = difference(Unit::DegreesCelsius);
    for (point, unit) in [
        (None, Some(celsius)),
        (Some(celsius), None),
        (Some(celsius), Some(fahrenheit)),
        (Some(fahrenheit), Some(between)),
        (Some(celsius), Some(between)),
    ] {
        let mut input = full("TSup", 2);
        (input.binding.point_unit, input.binding.unit) = (point, unit);
        let why = match (point, unit) {
            (Some(from), Some(to)) => {
                NotConvertible::NoConversion(Conversion::between(from, to).unwrap_err())
            }
            (point, input) => NotConvertible::OneUnit { point, input },
        };
        let refused = BindingContent::new(MADE.key(), equipment(), [input]).unwrap_err();
        assert_eq!(refused, NotABinding::Units(name(), why));
        let words = refused.to_string();
        let code = |it: Option<PointUnit>| it.map_or("no unit", |it| it.unit.code());
        for named in ["\"TSup\"", code(point), code(unit)] {
            assert!(words.contains(named), "{words}");
        }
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
        "point_unit = NULL",
        "point_scale = NULL",
        "point_scale = 'x'",
        "unit = NULL",
        "scale = NULL",
        "point_unit = NULL, point_scale = NULL",
        "unit = NULL, scale = NULL",
        "point_unit = NULL, unit = NULL",
        "range_low = NULL",
        "max_age_ns = 0",
    ] {
        assert!(!is_taken(refused), "{refused}");
    }
    assert!(is_taken("fault_reason = 'Another one'"));
    // No rule of the table stops this one. Whoever reads the binding does.
    assert!(is_taken("fault_reason = '-'"));
    assert!(is_taken(
        "point_unit = NULL, point_scale = NULL, unit = NULL, scale = NULL"
    ));
    let columns = "program_key, equipment, saved_utc_us, saved_by_file, digest";
    let second = |id: &str| {
        let head = format!("INSERT INTO runtime_binding (id, {columns})");
        let sql = format!("{head} SELECT {id}, {columns} FROM runtime_binding LIMIT 1");
        other.execute(&sql, []).is_ok()
    };
    let of_binding = |set: &str| {
        let sql = format!("UPDATE runtime_binding SET {set}");
        other.execute(&sql, []).is_ok()
    };
    for refused in [
        // No program revision has this key.
        "program_key = zeroblob(32)",
        // Two have saved it, or nobody, or a person without a name.
        "saved_by = 'x', saved_by_name = 'x'",
        "saved_by_file = NULL",
        "saved_by_file = NULL, saved_by = 'x'",
    ] {
        assert!(!of_binding(refused), "{refused}");
    }
    assert!(of_binding(
        "saved_by_file = NULL, saved_by = 'x', saved_by_name = 'x'"
    ));
    assert!(of_binding(
        "saved_by_file = zeroblob(32), saved_by = NULL, saved_by_name = NULL"
    ));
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
    let units = |point: Option<PointUnit>, unit: Option<PointUnit>| {
        changed(&|it| (it.binding.point_unit, it.binding.unit) = (point, unit))
    };
    let reason = "It judges the sensor";
    let fault = |fault: DeviceFault| changed(&|it| it.binding.device_fault = fault.clone());
    let chosen = |by: Author| changed(&|it| it.chosen_by = by.clone());
    let file = |content: &[u8]| node_file(content);
    for other in [
        changed(&|it| it.binding.input.push('2')),
        changed(&|it| it.binding.point = id(3)),
        units(None, None),
        units(
            Some(reading(Unit::DegreesFahrenheit)),
            Some(reading(Unit::DegreesCelsius)),
        ),
        // The one of the two alone, and the other.
        units(
            Some(difference(Unit::Kelvins)),
            Some(difference(Unit::DegreesCelsius)),
        ),
        units(
            Some(difference(Unit::DegreesFahrenheit)),
            Some(difference(Unit::Kelvins)),
        ),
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
