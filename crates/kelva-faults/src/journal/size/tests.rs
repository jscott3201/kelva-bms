//! That the longest event is made of the longest of everything, how long it is for the rules of the library, and that one of
//! the longest there may be is stored. That no event is longer is shown where events are made, in the recorder.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, SimulatedClock};
use kelva_base::journal::{LONGEST_BODY, Stamps};
use kelva_base::store::Done;
use kelva_points::table::Quality;
use kelva_runtime::frame::{Answer, InputRecord, NotEvaluated, Output, RunStart};
use proptest::prelude::*;
use serde_json::Value as Json;

use super::*;
use crate::event::{AnswerEvent, StoredState, StoredStateCode};
use crate::store::{StoreError, insertion, open_to_record};
use crate::tests::events::{event, found, read_after};
use crate::tests::fan::{Fan, Folder, recorder_id, rule};

fn in_json(text: &str) -> usize {
    serde_json::to_string(text).unwrap().len()
}

/// Values of this kind as a device, a program and an engine can give them: of any bits, and long and full of what JSON
/// writes as more than one byte.
pub(crate) fn any_of(kind: Kind) -> BoxedStrategy<Value> {
    match kind {
        Kind::Number => any::<u64>()
            .prop_map(|bits| Value::Number(f64::from_bits(bits)))
            .boxed(),
        Kind::Boolean => any::<bool>().prop_map(Value::Boolean).boxed(),
        Kind::Multistate => any::<u64>().prop_map(Value::Multistate).boxed(),
        Kind::Text => any_text()
            .prop_map(|text| Value::Text(FieldText::new(&text)))
            .boxed(),
    }
}

/// Texts from outside before anybody has cut or cleaned them, of one kind of piece or of all of them.
pub(crate) fn any_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        Just("\"".to_owned()),
        Just("\\".to_owned()),
        Just("\u{1}".to_owned()),
        Just("\n".to_owned()),
        any::<char>().prop_map(String::from),
        "[a-z_A-Z]{1,8}",
    ];
    // The longest are longer than all that the other texts of an event leave free.
    prop_oneof![
        (piece.clone(), 0..5000_usize).prop_map(|(piece, count)| piece.repeat(count)),
        prop::collection::vec(piece, 0..300).prop_map(|pieces| pieces.concat()),
    ]
}

pub(crate) fn any_kind() -> impl Strategy<Value = Kind> {
    prop::sample::select(vec![
        Kind::Number,
        Kind::Boolean,
        Kind::Multistate,
        Kind::Text,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn no_value_is_longer_than_the_longest_of_its_kind_and_none_than_the_longest_text(
        (kind, value) in any_kind().prop_flat_map(|kind| (Just(kind), any_of(kind))),
    ) {
        let longest = in_json(&longest_value(kind));
        prop_assert_eq!(value.kind(), kind);
        prop_assert!(in_json(&value.to_stored()) <= longest);
        prop_assert!(longest <= in_json(&longest_value(Kind::Text)));
    }
}

/// Goes through `value`, which `schema` describes, and gives back the texts that are no words of a list, with their fields.
fn texts_of<'v>(
    defs: &Json,
    field: &str,
    schema: &Json,
    value: &'v Json,
) -> Vec<(String, &'v str)> {
    if let Some(name) = schema.get("$ref") {
        let name = name.as_str().unwrap().strip_prefix("#/$defs/").unwrap();
        return texts_of(defs, field, &defs[name], value);
    }
    if let Some(either) = schema.get("anyOf") {
        return texts_of(defs, field, &either[0], value);
    }
    if let Some(words) = schema.get("enum") {
        let words = words.as_array().unwrap().iter().filter_map(Json::as_str);
        let longest = words.map(str::len).max();
        assert_eq!(value.as_str().map(str::len), longest, "{field}");
        return Vec::new();
    }
    let types = match &schema["type"] {
        Json::Array(types) => types[0].as_str(),
        one => one.as_str(),
    };
    match types.unwrap() {
        "integer" => {
            let longest = match schema["format"].as_str() {
                Some("uint64") => Json::from(u64::MAX),
                Some("int64") => Json::from(i64::MIN),
                other => panic!("{field}: what is the longest {other:?}?"),
            };
            assert_eq!(*value, longest, "{field}");
        }
        "boolean" => assert_eq!(*value, Json::from(false), "{field}"),
        "string" => return vec![(field.to_owned(), value.as_str().unwrap())],
        "array" => {
            let items = value.as_array().unwrap();
            assert!(!items.is_empty(), "{field}");
            let items = items.iter();
            return items
                .flat_map(|item| texts_of(defs, field, &schema["items"], item))
                .collect();
        }
        "object" => {
            let fields = schema["properties"].as_object().unwrap();
            assert_eq!(fields.len(), value.as_object().unwrap().len(), "{field}");
            let of_each = |(name, schema): (&String, _)| {
                let path = format!("{field}.{name}");
                texts_of(defs, path.trim_start_matches('.'), schema, &value[name])
            };
            return fields.iter().flat_map(of_each).collect();
        }
        other => panic!("{field}: what is the longest {other}?"),
    }
    Vec::new()
}

/// The schema of the body says which fields there are. So another field makes this fail until somebody has said how long it
/// can be: in the longest event, and for a text here as well.
#[test]
fn every_field_of_the_longest_event_has_the_longest_value_that_it_can_have() {
    let schema = include_str!("../../../journal/faults.rule.answered.json");
    let schema: Json = serde_json::from_str(schema).unwrap();
    let rule = rule();
    let program = rule.identity();
    // The second name is shorter, and longer in JSON.
    let names = ["a_name", "\"\"\"\"\""];
    let outputs = [("y", Kind::Number)];
    let longest = longest_event("X-1", program, names.into_iter(), outputs.into_iter());
    let longest = serde_json::to_value(&longest).unwrap();

    let mut texts = texts_of(&schema["$defs"], "", &schema, &longest);
    let key = program.key.to_string();
    let (any_text, number) = ("\"".repeat(256), "number:-2.2250738585072014e-308");
    let any_value = format!("text:{any_text}");
    let mut expected = [
        ("content_id", &*program.content_id),
        ("engine_message", &any_text),
        ("engine_version", &program.engine_version),
        ("held_input", names[1]),
        ("inputs.name", names[0]),
        ("inputs.name", names[1]),
        ("inputs.value", &any_value),
        ("inputs.value", &any_value),
        ("outputs.name", "y"),
        ("outputs.value", number),
        ("program_key", &key),
        ("rule", "X-1"),
    ]
    .map(|(field, text)| (field.to_owned(), text));
    texts.sort();
    expected.sort();
    assert_eq!(texts, expected);
}

/// The recorder cuts a name, and what cannot be seen in it becomes a character of three bytes. It has every input, also when
/// two have one name after the cut.
#[test]
fn the_longest_event_has_every_name_as_the_recorder_writes_it() {
    let unseen = "\n".repeat(80);
    let [one, other] = ["a", "b"].map(|end| "x".repeat(256) + end);
    let names = [&*unseen, &one, &other];
    let program = rule();
    let outputs = [(&*unseen, Kind::Boolean)].into_iter();
    let longest = longest_event(&unseen, program.identity(), names.into_iter(), outputs);

    let written = "\u{fffd}".repeat(80);
    let cut = "x".repeat(256);
    assert_eq!(
        [&unseen, &one, &other].map(|name| bounded(name)),
        [&*written, &cut, &cut]
    );
    assert_eq!(longest.rule, written);
    let inputs: Vec<_> = longest.inputs.iter().map(|input| &*input.name).collect();
    assert_eq!(inputs, [&*written, &cut, &cut]);
    let outputs: Vec<_> = longest.outputs.iter().map(|output| &*output.name).collect();
    assert_eq!(outputs, [written]);
}

/// An event that has as much as a record can hold.
fn event_with_the_most(names: &[&str], outputs: &[(&str, Kind)]) -> AnswerEvent {
    let mut event = event(Answer::NotEvaluated(NotEvaluated::EngineRefused(
        longest_text(),
    )));
    let most = || Duration::from_nanos(u64::MAX);
    (event.session, event.frame, event.refused) = (u64::MAX, u64::MAX, u64::MAX);
    (event.lost.frames, event.lost.events) = (u64::MAX, u64::MAX);
    event.run.number = u64::MAX;
    event.run.cause = RunStart::NotContinuous;
    event.run.stored_state = StoredState::new(StoredStateCode::GapTooLong, Some(most()));
    event.run.offset = Duration::from_millis(u64::MAX);
    (event.run.origin, event.engine_time, event.due) = (most(), most(), most());
    event.continuous = false;
    let input = |name: &&str| InputRecord {
        name: (*name).into(),
        value: Some(Value::Text(FieldText::new(&longest_text()))),
        quality: Some(Quality::NeverRead),
        flags: Some(Default::default()),
    };
    event.inputs = names.iter().map(input).collect();
    let output = |(name, kind): &(&str, Kind)| Output {
        name: (*name).into(),
        value: Value::from_stored(&longest_value(*kind)).unwrap(),
    };
    event.outputs = outputs.iter().map(output).collect();
    event
}

/// The bytes of the body of this event, counted here and not by what is tested.
pub(crate) fn length_of(event: &AnswerEvent) -> usize {
    let body = serde_json::to_string(&RuleAnswered::from(event));
    body.unwrap().len()
}

/// So a rule is not refused for an event that no record can hold. The event here has a text for each input. A record can hold
/// that, but no node of today makes one, and an event with numbers is [much shorter](longest_event).
#[test]
fn the_longest_event_is_hardly_longer_than_one_that_can_be() {
    let (names, outputs) = (["short", "the_longest_name_of_all"], [("y", Kind::Number)]);
    let mut event = event_with_the_most(&names, &outputs);
    // Nobody cleans the name that the engine has for a program, and six bytes are written for the first of these.
    event.subject.program.content_id = "\u{1}\"\\".repeat(100);
    let (program, rule) = (&event.subject.program, &event.subject.rule);
    let longest = longest_event(rule, program, names.into_iter(), outputs.into_iter());
    let slack = length(&longest).checked_sub(length_of(&event)).unwrap();
    // The word of the halt, the held input and its cause, in quotation marks and not `null`; a longer word for the stored
    // state, which has no gap; and times and numbers with a few digits less.
    assert!(slack < 120, "{slack}");
}

/// The names of the inputs and outputs of a program, as its bundle has them.
fn ports(graph: &[u8]) -> [Vec<String>; 2] {
    let graph: Json = serde_json::from_slice(graph).unwrap();
    let nodes = graph["@graph"].as_array().unwrap();
    // The program is the only block that has others in it.
    let has_blocks = |node: &&Json| node.get("S231:containsBlock").is_some();
    let programs: Vec<_> = nodes.iter().filter(has_blocks).collect();
    assert_eq!(programs.len(), 1);
    ["S231:hasInput", "S231:hasOutput"].map(|which| {
        let ports = match &programs[0][which] {
            Json::Array(ports) => ports.clone(),
            one => vec![one.clone()],
        };
        let own_name = |port: &Json| {
            let id = port["@id"].as_str().unwrap();
            id.rsplit_once('.').unwrap().1.to_owned()
        };
        let mut names: Vec<_> = ports.iter().map(own_name).collect();
        names.sort();
        names
    })
}

/// A fifth of the room is left for what a later rule or a longer body needs.
#[test]
fn the_largest_rule_of_the_library_fits_with_a_fifth_to_spare() {
    let of = |bundle: &open_control_library::Bundle| {
        let [inputs, outputs] = ports(bundle.graph());
        let count = inputs.len() + outputs.len();
        // No output of a program is longer than a number.
        let outputs = outputs.iter().map(|name| (name.as_str(), Kind::Number));
        let inputs = inputs.iter().map(String::as_str);
        let longest = longest_event(bundle.id(), rule().identity(), inputs, outputs);
        (length(&longest), bundle.id(), count)
    };
    let (longest, id, count) = open_control_library::bundles()
        .iter()
        .map(of)
        .max()
        .unwrap();
    assert!(longest <= LONGEST_BODY / 5 * 4, "{id}: {longest}");
    // So that a longer one is seen where the library moves on or the body grows.
    assert_eq!((id, longest, count), ("FPB-0006", 5_270, 9));
}

/// No rule that can be loaded is so large, so the longest event is made up.
#[test]
fn a_rule_is_let_in_when_its_longest_event_fits_and_refused_for_one_byte_more() {
    let rule = rule();
    let of_this_rule = longest_event(rule.id(), rule.identity(), rule.inputs(), rule.outputs());
    assert_eq!(longest_event_fits(&rule), Ok(length(&of_this_rule)));

    let mut longest = of_this_rule;
    longest.content_id += &"x".repeat(LONGEST_BODY - length(&longest));
    assert_eq!(fits(&longest), Ok(16_384));
    longest.content_id.push('x');
    let refused = fits(&longest).unwrap_err();
    let expected = EventTooLong {
        rule: "AHU-0039".to_owned(),
        longest: 16_385,
    };
    assert_eq!(refused, expected);
    assert_eq!(
        refused.to_string(),
        "an event of the rule AHU-0039 can have 16385 bytes, and an entry of the node journal takes 16384 at most"
    );
}

/// The numbers that the text of [`longest_event`] names, for names of 20 bytes.
#[test]
fn a_rule_is_refused_from_23_number_inputs_on_and_82_would_fit_if_every_value_were_a_number() {
    let rule = rule();
    let of = |count: usize| {
        let names: Vec<_> = (0..count).map(|number| format!("{number:020}")).collect();
        let outputs = [("yFault", Kind::Boolean)].into_iter();
        let names = names.iter().map(String::as_str);
        longest_event("AHU-0039", rule.identity(), names, outputs)
    };
    let with_numbers = |mut event: RuleAnswered| {
        for input in &mut event.inputs {
            input.value = Some(longest_value(Kind::Number));
        }
        event
    };
    assert!(fits(&of(22)).is_ok() && fits(&of(23)).is_err());
    assert!(fits(&with_numbers(of(82))).is_ok() && fits(&with_numbers(of(83))).is_err());
    assert_eq!(length(&of(1)) - length(&with_numbers(of(1))), 486);
}

#[test]
fn a_rule_has_the_inputs_and_outputs_that_its_bundle_and_its_frames_have() {
    let rule = rule();
    let graph = open_control_library::bundle(rule.id()).unwrap().graph();
    let mut names = [
        rule.inputs().map(str::to_owned).collect::<Vec<_>>(),
        rule.outputs().map(|(name, _)| name.to_owned()).collect(),
    ];
    names.iter_mut().for_each(|names| names.sort());
    assert_eq!(names, ports(graph));

    let frame = Fan::new().until_clear().pop().unwrap();
    let seen = frame.inputs.iter().map(|input| &*input.name);
    assert!(seen.eq(rule.inputs()));
    let given = { frame.outputs.iter() }.map(|output| (&*output.name, output.value.kind()));
    assert!(given.eq(rule.outputs()));
}

/// What stands in an entry beside its body takes nothing of the room for the body, whatever it says.
#[test]
fn an_event_that_is_as_long_as_may_be_is_stored_and_one_with_a_byte_more_is_not() {
    let end = UNIX_EPOCH + Duration::from_micros(i64::MAX.unsigned_abs());
    let stamp = |at: SystemTime| {
        let trust = SimulatedTrust::untrusted().trust();
        let boot = BootId::new(&"b".repeat(64)).unwrap();
        let clock = SimulatedClock::starting_at(at).clock();
        let stamps = Stamps::new(clock, trust, boot, Some(i64::MAX.unsigned_abs()));
        stamps.unwrap().now()
    };
    for (found, is_late) in [(found(), false), (stamp(end), true)] {
        let folder = Folder::new();
        let mut event = event_with_the_most(&["x"; 20], &[]);
        event.session = 1;
        event.due = Duration::from_nanos(i64::MAX.unsigned_abs());
        (event.run.origin, event.engine_time) = (event.due, event.due);
        event.run.stored_state.as_mut().unwrap().gap = Some(event.due);
        let room = LONGEST_BODY - length_of(&event);
        event.subject.program.content_id += &"x".repeat(room);
        assert_eq!(length_of(&event), LONGEST_BODY);

        let mut writer = open_to_record(&folder.store()).unwrap();
        let change = insertion(&event, &found, recorder_id(), is_late).unwrap();
        assert_eq!(writer.change(&change), Ok(Done::Stored(Some(1))));
        let stored = read_after(&folder.file(), 0).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].event, event);

        event.subject.program.content_id.push('x');
        let refused = insertion(&event, &found, recorder_id(), is_late);
        assert_eq!(refused.err(), Some(StoreError::TooMuch));
    }
}
