//! That the figure for the longest event of a rule holds for whatever the recorder makes of a frame.

use std::sync::LazyLock;

use kelva_points::point::Kind;
use kelva_points::table::Quality;
use kelva_runtime::frame::{Frame, HeldInput, HoldCause, InputRecord, Output, RunStart};
use kelva_runtime::rule::ProgramIdentity;
use proptest::prelude::*;

use super::*;
use crate::journal::bounded;
use crate::journal::code::Code;
use crate::journal::size::tests::{any_kind, any_of, any_text, length_of};
use crate::journal::size::{length, longest_event};
use crate::tests::events::every_answer;

/// Any of a rule's answers, with a text of the engine or about one of these inputs.
fn any_answer(inputs: Vec<String>) -> impl Strategy<Value = Answer> {
    let answer = prop::sample::select(every_answer(HoldCause::ALL));
    let input = prop::sample::select(inputs);
    (answer, any_text(), input).prop_map(|(mut answer, text, input)| {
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

/// A rule of any names, and a frame of it as the runtime gives it, before anybody has cut or cleaned a text.
fn any_rule() -> impl Strategy<Value = (Vec<String>, Vec<(String, Kind)>, Frame)> {
    static FRAME: LazyLock<Frame> = LazyLock::new(|| Fan::new().frame_as_is());
    let inputs = prop::collection::vec(any_text(), 1..6);
    let outputs = prop::collection::vec((any_text(), any_kind()), 0..4);
    (inputs, outputs).prop_flat_map(|(inputs, outputs)| {
        let seen: Vec<_> = { inputs.iter().cloned() }
            .map(|name| {
                let value = prop::option::of(any_kind().prop_flat_map(any_of));
                let quality = prop::option::of(prop::sample::select(Quality::ALL));
                let flags = prop::option::of(any::<bool>());
                (value, quality, flags).prop_map(move |(value, quality, flags)| InputRecord {
                    name: name.as_str().into(),
                    value,
                    quality,
                    flags: flags.map(|out_of_service| DeviceFlags {
                        out_of_service,
                        ..DeviceFlags::default()
                    }),
                })
            })
            .collect();
        let given: Vec<_> = { outputs.iter().cloned() }
            .map(|(name, kind)| {
                any_of(kind).prop_map(move |value| Output {
                    name: name.as_str().into(),
                    value,
                })
            })
            .collect();
        let answer = any_answer(inputs.clone());
        let cause = prop::sample::select(RunStart::ALL);
        (answer, seen, given, cause, any::<u64>()).prop_map(
            move |(answer, seen, given, cause, number)| {
                let mut frame = Frame {
                    number,
                    engine_time: Duration::from_nanos(number),
                    answer,
                    inputs: seen,
                    outputs: given,
                    ..FRAME.clone()
                };
                (frame.run.number, frame.run.cause) = (number, cause);
                (inputs.clone(), outputs.clone(), frame)
            },
        )
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn no_event_of_a_rule_is_longer_than_the_figure_for_that_rule(
        (inputs, outputs, frame) in any_rule(),
        [id, content_id, engine_version] in prop::array::uniform3(any_text()),
    ) {
        // The engine names a program and itself, and nobody cuts that.
        let program = ProgramIdentity { content_id, engine_version, ..rule().identity().clone() };
        let names = outputs.iter().map(|(name, kind)| (name.as_str(), *kind));
        let figure = length(&longest_event(&id, &program, inputs.iter().map(String::as_str), names));

        let subject = Subject { rule: bounded(&id), program, equipment: equipment(1) };
        let clock = SimulatedClock::starting_at(fan::start()).clock();
        let mut changes = Changes::new(subject, PERIOD, stamps(clock));
        // The first frame of a session is an event whatever it says.
        let event = changes.take(frame).unwrap().event;
        let length = length_of(&event);
        prop_assert!(length <= figure, "{length} and {figure}");
    }
}
