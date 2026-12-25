//! That the figure for the longest event of a rule holds for whatever the recorder makes of a frame.
//!
//! In every second case all that can be long is at its longest, but for the names. So the longest event that there can be is
//! among them, and a figure that is only a little too low is found.

use std::fmt::Debug;
use std::iter;
use std::sync::{Arc, LazyLock};

use kelva_base::clock::{Moment, MonotonicTime};
use kelva_points::point::Kind;
use kelva_points::sample::Value;
use kelva_points::table::Quality;
use kelva_points::text::FieldText;
use kelva_runtime::frame::{Frame, HeldInput, HoldCause, InputRecord, Output, RunStart};
use kelva_runtime::gap::WhyUnknown;
use kelva_runtime::restart::Decision;
use kelva_runtime::rule::ProgramIdentity;
use kelva_runtime::snapshot::Refusal;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

use super::*;
use crate::event::Evaluated;
use crate::journal::code::Code;
use crate::journal::size::tests::{any_kind, any_of, any_text, length_of};
use crate::journal::size::{length, longest_event};
use crate::journal::{bounded, time_from_micros};
use crate::tests::events::every_answer;

/// It has as many digits as the highest number, and leaves room to count on.
const HIGH: u64 = u64::MAX - (1 << 40);

/// The lowest time that an entry holds, but for a microsecond.
const LOWEST_TIME: i64 = -i64::MAX;

/// The longest one, always or as often as any other.
fn longest_or<T: Clone + Debug + 'static>(
    is_longest: bool,
    longest: T,
    any: impl Strategy<Value = T> + 'static,
) -> BoxedStrategy<T> {
    if is_longest {
        Just(longest).boxed()
    } else {
        prop_oneof![Just(longest), any].boxed()
    }
}

/// A text from outside that JSON makes the most of, and that is longer than what is kept of it.
fn longest_text() -> String {
    "\"".repeat(300)
}

/// Written out and not taken from what is tested.
fn longest_of(kind: Kind) -> Value {
    match kind {
        Kind::Number => Value::Number(-2.225_073_858_507_201_4e-308),
        Kind::Boolean => Value::Boolean(false),
        Kind::Multistate => Value::Multistate(u64::MAX),
        Kind::Text => Value::Text(FieldText::new(&longest_text())),
    }
}

/// Every rule here has the program of this one, and a name of its own for it. To load a rule takes a while.
static PROGRAM: LazyLock<ProgramIdentity> = LazyLock::new(|| rule().identity().clone());

/// Any of a rule's answers, with a text of the engine or about one of these inputs.
fn any_answer(is_longest: bool, inputs: &[String]) -> impl Strategy<Value = Answer> + use<> {
    let parked = |why| Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Parked(why)));
    let longest = parked(Parked::ClockOutOfRange(String::new()));
    let answer = prop::sample::select(every_answer(HoldCause::ALL));
    let answer = longest_or(is_longest, longest, answer);
    let text = longest_or(is_longest, longest_text(), any_text());
    let in_json = |name: &&String| serde_json::to_string(name).unwrap().len();
    let longest_input = inputs.iter().max_by_key(in_json).unwrap().clone();
    let input = prop::sample::select(inputs.to_vec());
    let input = longest_or(is_longest, longest_input, input);
    (answer, text, input).prop_map(|(mut answer, text, input)| {
        let held = |held: &mut HeldInput| held.input = input.as_str().into();
        if let Answer::NotEvaluated(why) = &mut answer {
            match why {
                NotEvaluated::EngineRefused(message)
                | NotEvaluated::NotRunning(NotRunning::Parked(
                    Parked::ClockOutOfRange(message) | Parked::EngineNotBuilt(message),
                )) => *message = text,
                NotEvaluated::InputHeld(input) => held(input),
                NotEvaluated::NotRunning(NotRunning::Warming { waiting_for, .. }) => {
                    held(waiting_for);
                }
                NotEvaluated::NotRunning(_) | NotEvaluated::Restarted => {}
            }
        }
        answer
    })
}

/// What an input of this name can be in a frame, of any kind whatever the rule takes.
fn any_input(is_longest: bool, name: &str) -> impl Strategy<Value = InputRecord> + use<> {
    let any_value = any_kind().prop_flat_map(any_of);
    let longest = Some(longest_of(Kind::Text));
    let value = longest_or(is_longest, longest, prop::option::of(any_value));
    let any_quality = prop::option::of(prop::sample::select(Quality::ALL));
    let quality = longest_or(is_longest, Some(Quality::NeverRead), any_quality);
    let any_flags = any::<bool>().prop_map(|out_of_service| DeviceFlags {
        out_of_service,
        ..DeviceFlags::default()
    });
    let longest = Some(DeviceFlags::default());
    let flags = longest_or(is_longest, longest, prop::option::of(any_flags));
    let name: Arc<str> = name.into();
    (value, quality, flags).prop_map(move |(value, quality, flags)| InputRecord {
        name: Arc::clone(&name),
        value,
        quality,
        flags,
    })
}

/// A rule of any names, what its recorder has seen and counted, and the frame that comes next as the runtime gives it,
/// before anybody has cut or cleaned a text.
#[derive(Clone, Debug)]
struct Case {
    inputs: Vec<String>,
    outputs: Vec<(String, Kind)>,
    session: u64,
    /// What it could not store, and the time of the last frame with an answer.
    refused: u64,
    lost: Lost,
    evaluated: Moment,
    frame: Frame,
}

/// The names of a rule: short ones, as the library has them, or any.
fn any_names() -> impl Strategy<Value = (Vec<String>, Vec<(String, Kind)>)> {
    let short = || "[a-z_A-Z]{1,8}";
    let some = prop::collection::vec((any_text(), any_kind()), 0..4);
    // So many that a few bytes more of each are seen.
    let kind = prop_oneof![Just(Kind::Number), any_kind()];
    let many = (kind, prop::collection::vec(short(), 0..60)).prop_map(|(kind, names)| {
        let of_the_kind = names.into_iter().map(|name| (name, kind));
        of_the_kind.collect::<Vec<_>>()
    });
    let inputs = prop_oneof![
        prop::collection::vec(short(), 1..6),
        prop::collection::vec(any_text(), 1..6),
    ];
    (inputs, prop_oneof![some, many])
}

fn any_case() -> impl Strategy<Value = Case> {
    static FRAME: LazyLock<Frame> = LazyLock::new(|| Fan::new().frame_as_is());
    let names = (any::<bool>(), any_names());
    names.prop_flat_map(|(is_longest, (inputs, outputs))| {
        let number = || longest_or(is_longest, HIGH, 0..=HIGH);
        let time = || {
            let any_time = LOWEST_TIME..=i64::MAX;
            longest_or(is_longest, LOWEST_TIME, any_time).prop_map(|micros| {
                let time = time_from_micros(micros).unwrap();
                SimulatedClock::starting_at(time).clock().now()
            })
        };
        let seen = inputs.iter().map(|name| any_input(is_longest, name));
        let given = outputs.iter().map(|(name, kind)| {
            let name: Arc<str> = name.as_str().into();
            longest_or(is_longest, longest_of(*kind), any_of(*kind)).prop_map(move |value| Output {
                name: Arc::clone(&name),
                value,
            })
        });
        let cause = prop::sample::select(RunStart::ALL);
        let what_it_says = (
            any_answer(is_longest, &inputs),
            seen.collect::<Vec<_>>(),
            given.collect::<Vec<_>>(),
            longest_or(is_longest, RunStart::NotContinuous, cause),
        );
        let numbers = prop::array::uniform10(number());
        // The longest code has no gap, and is shorter than the longest one with a gap.
        type Decides = Option<fn(Duration) -> Decision>;
        let decisions: [Decides; 3] = [
            None,
            Some(|_| Decision::GapUnknown(WhyUnknown::TimeMayBeLost)),
            Some(|_| Decision::Refused(Refusal::OtherEngineVersion(String::new()))),
        ];
        let too_long: Decides = Some(Decision::GapTooLong);
        let decided = longest_or(
            is_longest,
            too_long,
            prop::sample::select(decisions.to_vec()),
        );
        (what_it_says, numbers, decided, time(), time()).prop_map(
            move |((answer, seen, given, cause), numbers, decided, evaluated, read_at)| {
                let [
                    run,
                    number,
                    engine_time,
                    origin,
                    due,
                    session,
                    refused,
                    frames,
                    events,
                    gap,
                ] = numbers;
                let at = |nanos| MonotonicTime::from_origin(Duration::from_nanos(nanos));
                let mut frame = Frame {
                    number,
                    engine_time: Duration::from_nanos(engine_time),
                    due: at(due),
                    read_at,
                    answer,
                    continuous: false,
                    inputs: seen,
                    outputs: given,
                    ..FRAME.clone()
                };
                (frame.run.number, frame.run.cause) = (run, cause);
                frame.run.origin = at(origin);
                let gap = Duration::from_nanos(gap);
                frame.run.decided = decided.map(|decides| (&decides(gap)).into());
                Case {
                    inputs: inputs.clone(),
                    outputs: outputs.clone(),
                    session,
                    refused,
                    lost: Lost { frames, events },
                    evaluated,
                    frame,
                }
            },
        )
    })
}

/// How long the event is that the recorder makes of the frame, and what the figure for the rule is.
fn length_and_figure(case: Case, id: &str, program: ProgramIdentity) -> (usize, usize) {
    let inputs = case.inputs.iter().map(String::as_str);
    let outputs = case.outputs.iter();
    let outputs = outputs.map(|(name, kind)| (name.as_str(), *kind));
    let figure = length(&longest_event(id, &program, inputs, outputs));

    let rule = bounded(id);
    let subject = Subject {
        rule,
        program,
        equipment: equipment(1),
    };
    let clock = SimulatedClock::starting_at(fan::start()).clock();
    let mut changes = Changes::new(subject, PERIOD, stamps(clock));
    changes.is_session(case.session, Evaluated::default(), iter::empty());
    // The time of the session counts from the run of the first frame. Its number is of no other frame here, so that the next
    // one is an event whatever it says.
    let zero = MonotonicTime::from_origin(Duration::ZERO);
    let mut first = case.frame.clone();
    (first.answer, first.read_at) = (Answer::Clear, case.evaluated);
    (first.run.number, first.run.origin, first.due) = (u64::MAX, zero, zero);
    let mut given_up = changes.take(first).unwrap().event;
    (given_up.refused, given_up.lost) = (case.refused, case.lost);
    changes.is_missing(&given_up);
    let event = changes.take(case.frame).unwrap().event;
    (length_of(&event), figure)
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn no_event_of_a_rule_is_longer_than_the_figure_for_that_rule(
        case in any_case(),
        [id, content_id, engine_version] in prop::array::uniform3(any_text()),
    ) {
        // The engine names a program and itself, and nobody cuts that.
        let program = ProgramIdentity { content_id, engine_version, ..PROGRAM.clone() };
        let (length, figure) = length_and_figure(case, &id, program);
        prop_assert!(length <= figure, "{length} and {figure}");
    }
}

/// Else the property would say nothing of a figure that is a little too low. For a rule whose longest name has one letter the
/// longest event has 44 bytes less than the figure: 16 for the offset of the run, which is shorter than a period and not as
/// long as a number can be; 16 for the held input, its cause and the longest words, which no answer has beside a message of
/// the engine; eight for the longest word of a stored state, which none with a gap has; and four for times that end after 292
/// years. The names here have eight letters at most.
#[test]
fn a_tenth_of_the_cases_are_as_near_to_the_figure_as_the_longest_event_that_there_can_be() {
    let mut runner = TestRunner::deterministic();
    let one_case = |_| {
        let case = any_case().new_tree(&mut runner).unwrap().current();
        let (length, figure) = length_and_figure(case, "X-1", PROGRAM.clone());
        figure - length
    };
    let mut spare: Vec<_> = (0..200).map(one_case).collect();
    spare.sort_unstable();
    assert!(spare[20] <= 44 + 7, "{spare:?}");
}
