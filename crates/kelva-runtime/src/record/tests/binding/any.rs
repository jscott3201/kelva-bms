//! That any binding that can be saved comes back as it was, to the last bit.

use std::cell::RefCell;

use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;

use super::*;

/// A finite number, and often one at an end of what there is.
fn number() -> impl Strategy<Value = f64> {
    let ends = [
        0.0,
        -0.0,
        f64::MIN,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        -f64::from_bits(1),
        1.0,
        9_007_199_254_740_993.0,
    ];
    prop_oneof![
        proptest::sample::select(ends.to_vec()),
        any::<u64>()
            .prop_map(f64::from_bits)
            .prop_filter("it is finite", |it| it.is_finite()),
    ]
}

fn range() -> impl Strategy<Value = RangeInclusive<f64>> {
    (number(), number()).prop_map(|(one, other)| {
        if one <= other {
            one..=other
        } else {
            other..=one
        }
    })
}

fn author() -> impl Strategy<Value = Author> {
    let name = any::<String>().prop_filter_map("it is a name", |name| Name::new(&name).ok());
    prop_oneof![
        any::<[u8; 32]>().prop_map(|digest| Author::NodeFile(Digest::from_bytes(digest))),
        (any::<u8>(), name).prop_map(|(number, name)| Author::Person {
            id: id(number),
            name
        }),
    ]
}

fn device_fault() -> impl Strategy<Value = DeviceFault> {
    // Any text of the field, with whatever is replaced in it, and a letter so that it says something.
    let reason = any::<String>().prop_map(|text| FieldText::new(&format!("a{text}")));
    let reason = reason.prop_filter("it is whole", |reason| !reason.is_cut());
    prop_oneof![
        Just(DeviceFault::Hold),
        (reason, author()).prop_map(|(reason, approved_by)| DeviceFault::Pass {
            reason,
            approved_by
        }),
    ]
}

/// The unit of a point and that of a program, of all the pairs that convert.
fn units() -> impl Strategy<Value = (PointUnit, PointUnit)> {
    let each = || Unit::ALL.iter().copied();
    let all = each().flat_map(|from| each().map(move |to| (from, to)));
    let all = all.flat_map(|(from, to)| {
        [
            (reading(from), reading(to)),
            (difference(from), difference(to)),
        ]
    });
    let pairs = all.filter(|(from, to)| Conversion::between(*from, *to).is_ok());
    proptest::sample::select(pairs.collect::<Vec<_>>())
}

fn input() -> impl Strategy<Value = ChosenInput> {
    let name =
        any::<String>().prop_map(|text| FieldText::new(&format!("u{text}")).as_str().to_owned());
    let name = name.prop_filter("it can be shown", |name| {
        !name.contains(kelva_base::text::is_unsafe)
    });
    let out_of_service = prop_oneof![Just(OutOfService::Hold), Just(OutOfService::Pass)];
    let max_age = (1..=i64::MAX.unsigned_abs()).prop_map(Duration::from_nanos);
    let binding = (
        name,
        any::<u8>(),
        option::of(units()),
        option::of(max_age),
        option::of(range()),
        device_fault(),
        out_of_service,
    );
    (binding, author()).prop_map(
        |((input, point, units, max_age, range, device_fault, out_of_service), chosen_by)| {
            ChosenInput {
                binding: InputBinding {
                    input,
                    point: id(point),
                    point_unit: units.map(|(point, _)| point),
                    unit: units.map(|(_, program)| program),
                    max_age,
                    range,
                    device_fault,
                    out_of_service,
                },
                chosen_by,
            }
        },
    )
}

/// The bits of each range: two zeros are equal and not the same.
fn bits(content: &BindingContent) -> Vec<Option<[u64; 2]>> {
    let range = |input: &ChosenInput| {
        let range = input.binding.range.as_ref();
        range.map(|range| [range.start().to_bits(), range.end().to_bits()])
    };
    content.inputs().iter().map(range).collect()
}

thread_local! {
    /// One node for all cases, and how many bindings it has.
    static NODE: RefCell<(Node, u8)> = RefCell::new((Node::with_a_program(), 0));
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 200,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_binding_comes_back_as_it_was_saved(inputs in vec(input(), 0..6), saved_by in author()) {
        NODE.with_borrow_mut(|(node, count)| {
            // A failed case is tried again in smaller forms, and there are only so many ids.
            if *count == u8::MAX {
                (*node, *count) = (Node::with_a_program(), 0);
            }
            *count += 1;
            // Each is about another equipment, so none says the same as the one before it.
            let content = BindingContent::new(MADE.key(), id(*count), inputs);
            prop_assume!(!matches!(content, Err(NotABinding::BoundTwice(_))));
            let content = content.unwrap();
            prop_assert_eq!(node.saves(&content, &saved_by, *count), Ok(saved(*count)));
            let found = node.newest().unwrap().unwrap();
            prop_assert_eq!(&found.content, &content);
            prop_assert_eq!(bits(&found.content), bits(&content));
            prop_assert_eq!(&found.saved_by, &saved_by);
            prop_assert!(found.content.is_same_as(&content));
            Ok(())
        })?;
    }
}
