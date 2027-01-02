//! What holds for every file, whatever is in it.

use std::collections::BTreeSet;

use kelva_base::clock::Clock;
use kelva_node::configuration::{Configuration, check};
use kelva_points::command::Level;
use kelva_points::point::Accepts;
use kelva_points::table::Intake;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::Index;

use crate::fixture::{good, name_of, place_of};
use crate::made_up_zones::none;

/// Every reference in what the check took leads to something, as a second look at it finds.
fn assert_sound(configuration: &Configuration) {
    let site = configuration.site();
    let device = site.network().device.id;
    let mut points = BTreeSet::new();
    let mut addresses = BTreeSet::new();
    for it in site.points() {
        assert!(points.insert(it.point.id), "an id is there twice");
        assert_eq!(it.source.point, it.point.id);
        assert_eq!(it.source.device, device);
        let address = format!("{:?}", it.source.address);
        assert!(addresses.insert(address), "an address is there twice");
    }
    let mut allowed = BTreeSet::new();
    for point in configuration.allow_list() {
        assert!(
            points.contains(point),
            "a command to a point that is not there"
        );
        let mut points = site.points().iter();
        let it = points.find(|it| it.point.id == *point).unwrap();
        let is_text = matches!(it.point.accepts, Accepts::Text);
        assert!(!is_text, "a text is on the allow list");
        assert!(allowed.insert(point), "a point is twice on the allow list");
    }
    let zone = configuration.zone_of_the_check();
    assert!(zone.data().zone(zone.name()).is_ok(), "{zone:?}");
    assert!(configuration.api().ip().is_loopback());
    assert!(configuration.store().is_absolute());
    let slots = Level::ALL.map(|level| configuration.level_table().slot(level));
    assert!(slots.is_sorted_by(|strong, weak| strong < weak));
    assert!((1..=600).contains(&configuration.commands_per_minute().get()));

    let records = site.points().iter().map(|it| it.point.clone());
    let table = Intake::new(records, Clock::system(), 1)
        .unwrap()
        .latest_values();
    let rule = site.rule();
    rule.bind(site.inputs().iter().cloned(), &table).unwrap();
    let delay = rule
        .timers()
        .iter()
        .map(|timer| timer.length)
        .min()
        .unwrap();
    for input in site.inputs() {
        let mut records = site.points().iter().map(|it| &it.point);
        let point = records.find(|point| point.id == input.point).unwrap();
        assert!(
            point.stale_after < delay,
            "a fault could rest on a held value"
        );
    }
}

/// The check ends with one of its two answers, and each of them is whole.
fn assert_answered(file: &[u8]) {
    match check(file, &none()) {
        Ok(configuration) => assert_sound(&configuration),
        Err(refused) => {
            assert!(!refused.findings.is_empty());
            let lines = 1 + file.iter().filter(|&&byte| byte == b'\n').count();
            for finding in &refused.findings {
                assert!((1..=lines).contains(&place_of(finding).line), "{finding}");
                assert!(
                    !finding.to_string().contains(char::is_control),
                    "{finding:?}"
                );
                assert_ne!(name_of(&finding.problem), "Unfinished", "{finding}");
            }
        }
    }
}

/// One change to a text, at a place between two characters.
#[derive(Clone, Debug)]
enum Change {
    /// Takes this many characters out.
    Cut(Index, usize),
    /// Puts a piece in.
    Insert(Index, String),
    /// Takes a line out.
    CutLine(Index),
    /// Puts a copy of the first line behind the second.
    CopyLine(Index, Index),
    /// Gives the first line the value of the second, behind its `=`.
    CopyValue(Index, Index),
}

impl Change {
    fn apply(&self, text: &mut String) {
        let ends: Vec<usize> = text
            .char_indices()
            .map(|(at, _)| at)
            .chain([text.len()])
            .collect();
        let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
        if lines.is_empty() {
            return;
        }
        match self {
            Self::Cut(at, count) => {
                let begin = at.index(ends.len());
                let end = (begin + count).min(ends.len() - 1);
                text.replace_range(ends[begin]..ends[end], "");
                return;
            }
            Self::Insert(at, piece) => {
                text.insert_str(*at.get(&ends), piece);
                return;
            }
            Self::CutLine(at) => {
                lines.remove(at.index(lines.len()));
            }
            Self::CopyLine(from, to) => {
                let line = from.get(&lines).clone();
                lines.insert(to.index(lines.len()), line);
            }
            Self::CopyValue(to, from) => {
                let value = from.get(&lines).split_once(" = ");
                let to = to.index(lines.len());
                if let (Some((_, value)), Some((key, _))) = (value, lines[to].split_once(" = ")) {
                    lines[to] = format!("{key} = {value}");
                }
            }
        }
        *text = lines.concat();
    }
}

fn piece() -> impl Strategy<Value = String> {
    let tokens = [
        "\"",
        "'",
        "\"\"\"",
        "[",
        "]",
        "[[",
        "]]",
        "{",
        "}",
        "=",
        ".",
        ",",
        "\n",
        "\r",
        "\\",
        "#",
        " ",
        "0",
        "-",
        "1e999",
        "nan",
        "true",
        "pt_",
        "\u{0}",
        "\u{FEFF}",
        "\u{202E}",
        "\u{1F600}",
        "extra = 1\n",
        "[points]\n",
        "[[points]]\n",
        "[rule]\n",
        "a.b.c = 1\n",
        "1979-05-27",
    ];
    prop_oneof![
        proptest::sample::select(tokens.to_vec()).prop_map(str::to_owned),
        any::<char>().prop_map(String::from),
    ]
}

fn change() -> impl Strategy<Value = Change> {
    let at = any::<Index>;
    prop_oneof![
        (at(), 1..200_usize).prop_map(|(at, count)| Change::Cut(at, count)),
        (at(), piece()).prop_map(|(at, piece)| Change::Insert(at, piece)),
        at().prop_map(Change::CutLine),
        (at(), at()).prop_map(|(from, to)| Change::CopyLine(from, to)),
        (at(), at()).prop_map(|(to, from)| Change::CopyValue(to, from)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        // A failing case is lost when CI ends the job while it is still made smaller.
        max_shrink_time: 10_000,
        ..ProptestConfig::default()
    })]

    #[test]
    fn no_bytes_make_the_check_panic(file in vec(any::<u8>(), 0..2_000)) {
        assert_answered(&file);
    }

    /// Text that looks like TOML gets further than any bytes do.
    #[test]
    fn no_text_makes_the_check_panic(pieces in vec(piece(), 0..200)) {
        assert_answered(pieces.concat().as_bytes());
    }

    #[test]
    fn a_changed_file_is_refused_or_sound(changes in vec(change(), 1..4)) {
        let mut text = good();
        for change in &changes {
            change.apply(&mut text);
        }
        assert_answered(text.as_bytes());
    }

    /// Only values change places, so the text stays TOML and the later passes run.
    #[test]
    fn a_file_whose_values_change_places_is_refused_or_sound(
        places in vec((any::<Index>(), any::<Index>()), 1..4),
    ) {
        let mut text = good();
        for (to, from) in places {
            Change::CopyValue(to, from).apply(&mut text);
        }
        assert_answered(text.as_bytes());
    }
}

/// What holds for every file also has to hold for one that the check takes.
#[test]
fn the_good_file_is_sound() {
    assert_sound(&check(good().as_bytes(), &none()).unwrap());
}
