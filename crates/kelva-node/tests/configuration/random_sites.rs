//! Files with a random site in them: each gives rows that a revision takes, and reads back as the site that it says.

use std::fmt::Write as _;
use std::sync::LazyLock;

use kelva_base::id::kind;
use kelva_model::check::of_rows;
use kelva_node::configuration::{MAX_POINTS, rows_of};
use kelva_points::point::Unit;
use kelva_points::text::FieldText;
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use proptest::sample::select;

use crate::fixture::{COMMAND, STATUS, accepted, good, id};
use crate::rows::{assert_same, read, through_a_revision};

/// The largest number that a row holds.
const LARGEST: f64 = 9_007_199_254_740_991.0;

/// A point, without its id and the number of its object.
#[derive(Clone, Debug)]
struct Made {
    name: String,
    object_type: &'static str,
    /// The lines of its kind, its unit and its range.
    values: String,
    stale_after: u16,
    is_allowed: bool,
}

/// `text` as TOML has it.
fn toml(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A text that the file takes, so with a letter in it.
fn words() -> impl Strategy<Value = String> {
    let is_kept = |text: &String| FieldText::new(text).as_str() == text;
    // The last one is a letter that nobody can see, with something beside it.
    let letters = select(vec!["a", "7", "Ö", "中", "\u{3164}!"]);
    (vec(any::<char>(), 0..40), letters).prop_map(move |(chars, letter)| {
        let kept = chars.into_iter().map(String::from).filter(is_kept);
        kept.chain([letter.to_owned()]).collect()
    })
}

/// Two numbers that rise, often one of the ends of what a row can hold.
fn numbers() -> impl Strategy<Value = (f64, f64)> {
    let ends = select(vec![
        -LARGEST,
        1.0 - LARGEST,
        -0.0,
        5e-324,
        1e-7,
        0.1,
        100.0,
        LARGEST,
    ]);
    let number = prop_oneof![ends, -1e6..1e6, -LARGEST..LARGEST];
    (number.clone(), number)
        .prop_map(|(one, other)| (one.min(other), one.max(other)))
        .prop_filter("they rise", |(lowest, highest)| lowest < highest)
}

fn kind() -> impl Strategy<Value = (&'static str, String)> {
    let number = (
        select(vec!["analog-input", "analog-output", "analog-value"]),
        option::of((
            select(Unit::ALL.to_vec()),
            select(vec!["unit", "stated_unit"]),
            select(vec!["absolute", "difference"]),
        )),
        numbers(),
    );
    let number = number.prop_map(|(object, unit, (lowest, highest))| {
        let unit = match unit {
            Some((unit, key, scale)) => format!("{key} = {:?}\nscale = {scale:?}", unit.code()),
            None => "unit = \"none\"".to_owned(),
        };
        (
            object,
            format!("kind = \"number\"\n{unit}\nrange = [{lowest:?}, {highest:?}]\n"),
        )
    });
    let states = (
        select(vec![
            "multi-state-input",
            "multi-state-output",
            "multi-state-value",
        ]),
        1..u32::MAX,
        prop_oneof![Just(u32::MAX), 1..100_u32],
    );
    let states = states.prop_map(|(object, first, more)| {
        let last = first.saturating_add(more);
        (
            object,
            format!("kind = \"multistate\"\nrange = [{first}, {last}]\n"),
        )
    });
    let boolean = select(vec!["binary-input", "binary-output", "binary-value"]);
    prop_oneof![
        3 => number,
        1 => states,
        1 => boolean.prop_map(|object| (object, "kind = \"boolean\"\n".to_owned())),
        1 => Just(("characterstring-value", "kind = \"text\"\n".to_owned())),
    ]
}

fn made() -> impl Strategy<Value = Made> {
    (words(), kind(), 13..=900_u16, any::<bool>()).prop_map(
        |(name, (object_type, values), stale_after, is_allowed)| {
            let is_allowed =
                is_allowed && !object_type.ends_with("input") && !values.contains("text");
            Made {
                name,
                object_type,
                values,
                stale_after,
                is_allowed,
            }
        },
    )
}

/// The lines of an input behind its point.
fn input() -> impl Strategy<Value = String> {
    let does = option::of(select(vec!["hold", "pass"]));
    (option::of(option::of(words())), does).prop_map(|(fault, out_of_service)| {
        let mut lines = String::new();
        match fault {
            Some(Some(reason)) => {
                let reason = toml(&reason);
                write!(
                    lines,
                    "device_fault = \"pass\"\ndevice_fault_reason = {reason}\n"
                )
                .unwrap();
            }
            Some(None) => lines.push_str("device_fault = \"hold\"\n"),
            None => {}
        }
        if let Some(does) = out_of_service {
            writeln!(lines, "out_of_service = {does:?}").unwrap();
        }
        lines
    })
}

static GOOD: LazyLock<String> = LazyLock::new(good);

/// The good file from the one to the other.
fn between(begin: &str, end: &str) -> &'static str {
    let (_, rest) = GOOD.split_at(GOOD.find(begin).unwrap());
    &rest[..rest.find(end).unwrap()]
}

/// A file with these points, of which the first two feed the rule, and the rest of the good one. The ids of the points rise
/// from one to the next, or fall: the rows of a site are always in the order of the ids.
fn file(
    points: &[Made],
    inputs: &[String; 2],
    zone: Option<&str>,
    [is_loopback, ids_fall]: [bool; 2],
    instance: u32,
) -> String {
    let count = u16::try_from(points.len()).unwrap();
    let point = |number: u16| match ids_fall {
        true => id::<kind::Point>(count + 1 - number),
        false => id::<kind::Point>(number),
    };
    let device = id::<kind::Device>(1);
    let network = id::<kind::Network>(1);
    let mut text = String::new();
    if let Some(zone) = zone {
        write!(text, "[site]\ntime_zone = {zone:?}\n").unwrap();
    }
    let (node, broadcast, station) = if is_loopback {
        ("127.0.0.1", "127.0.0.1", "127.0.0.2:1")
    } else {
        ("192.0.2.10", "255.255.255.255", "203.0.113.7:65535")
    };
    write!(
        text,
        "[network]\nid = \"{network}\"\ninterface = \"{node}\"\nport = 47808\nbroadcast = \"{broadcast}\"\n\
         [device]\nid = \"{device}\"\ninstance = {instance}\naddress = \"{station}\"\n"
    )
    .unwrap();
    let mut allowed = String::new();
    for (number, it) in (1_u16..).zip(points) {
        let id = point(number);
        let object = instance - u32::from(number);
        write!(
            text,
            "[[points]]\nid = \"{id}\"\nname = {}\ndevice = \"{device}\"\nobject_type = {:?}\nobject_instance = {object}\n\
             property = \"present-value\"\n{}stale_after_seconds = {}\n",
            toml(&it.name), it.object_type, it.values, it.stale_after,
        )
        .unwrap();
        if it.is_allowed {
            write!(allowed, "\"{id}\", ").unwrap();
        }
    }
    text.push_str(between("[rule]", "[[rule.inputs]]"));
    for (number, (name, lines)) in (1..).zip([COMMAND, STATUS].iter().zip(inputs)) {
        let point = point(number);
        write!(
            text,
            "[[rule.inputs]]\ninput = \"{name}\"\npoint = \"{point}\"\n{lines}"
        )
        .unwrap();
    }
    text.push_str(between("[level_table]", "[allow_list]"));
    write!(text, "[allow_list]\npoints = [{allowed}]\n").unwrap();
    text.push_str(&GOOD[GOOD.find("[store]").unwrap()..]);
    text
}

/// Asserts that a revision takes the rows of this file, and that they say its site.
fn assert_read_back(text: &str) {
    let file = accepted(text);
    let rows = rows_of(file.site()).unwrap();
    let findings = of_rows(&rows);
    assert!(findings.is_empty(), "{findings}");
    let stored = through_a_revision(&rows).unwrap();
    assert_eq!(stored, rows);
    let read = read(&stored, &file).unwrap_or_else(|refused| panic!("{refused}"));
    assert_same(&read, file.site());
    assert_eq!(rows_of(&read).unwrap(), rows);
}

/// A whole file with a random site in it.
pub fn files() -> impl Strategy<Value = String> {
    let of_the_fan = || (words(), 13..=14_u16, any::<bool>());
    let others = prop_oneof![24 => vec(made(), 0..12), 1 => vec(made(), MAX_POINTS - 2)];
    let zone = option::of(select(vec!["America/Chicago", "Etc/UTC", "US/Central"]));
    let instance = prop_oneof![Just(4_194_302_u32), 256..4_194_302_u32];
    let parts = (
        [of_the_fan(), of_the_fan()],
        others,
        [input(), input()],
        zone,
        any::<[bool; 2]>(),
        instance,
    );
    parts.prop_map(|(fan, others, inputs, zone, ways, instance)| {
        let fan = fan.map(|(name, stale_after, is_allowed)| Made {
            name,
            stale_after,
            is_allowed,
            object_type: "binary-value",
            values: "kind = \"boolean\"\n".to_owned(),
        });
        let points: Vec<_> = fan.into_iter().chain(others).collect();
        file(&points, &inputs, zone, ways, instance)
    })
}

proptest! {
    // To make a file with 256 points smaller can take longer than a test may.
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        max_shrink_time: 10_000,
        ..ProptestConfig::default()
    })]

    #[test]
    fn a_site_is_read_back_from_its_rows_as_the_file_says_it(text in files()) {
        assert_read_back(&text);
    }
}

/// Each character that there is, beside a letter.
#[test]
fn a_name_with_any_character_that_the_file_takes_is_read_back() {
    let kept = ('\0'..=char::MAX).filter(|ch| {
        let name = format!("a{ch}");
        FieldText::new(&name).as_str() == name
    });
    let mut names = vec!["a".to_owned()];
    for ch in kept {
        if names.last().unwrap().len() + ch.len_utf8() > FieldText::MAX_LEN {
            names.push("a".to_owned());
        }
        names.last_mut().unwrap().push(ch);
    }
    assert!(names.len() > 10_000, "{}", names.len());
    let point = |name: &String| Made {
        name: name.clone(),
        object_type: "binary-value",
        values: "kind = \"boolean\"\n".to_owned(),
        stale_after: 14,
        is_allowed: false,
    };
    // A file has room for so many names of this length.
    for names in names.chunks(200) {
        let points: Vec<_> = names.iter().map(point).collect();
        let points = if points.len() < 2 {
            [&points[..], &points].concat()
        } else {
            points
        };
        assert_read_back(&file(&points, &Default::default(), None, [false; 2], 1_000));
    }
}
