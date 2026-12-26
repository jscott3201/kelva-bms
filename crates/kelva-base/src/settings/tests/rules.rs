//! The rules that every row of the register keeps and that the compiler does not see.

use super::*;

/// What is wrong with these declarations, each with its key.
fn faults(all: &[&Declaration]) -> Vec<(&'static str, &'static str)> {
    let mut faults = Vec::new();
    for (index, it) in all.iter().enumerate() {
        let mut hold = |holds: bool, fault| {
            if !holds {
                faults.push((it.key, fault));
            }
        };
        let is_first = all[..index].iter().all(|other| other.key != it.key);
        hold(is_first, "another setting has this key");
        hold(
            is_a_key(it.key),
            "the key is not words with dots between them",
        );
        let of_the_box = |scope: &&Scope| matches!(scope, Scope::Node | Scope::Part);
        let of_the_box = it.scopes.iter().filter(of_the_box).count();
        hold(!it.scopes.is_empty(), "it can be set nowhere");
        hold(
            of_the_box == 0 || of_the_box == it.scopes.len(),
            "it has scopes of the box and of the site",
        );
        // It changes live, and no site revision has it.
        let is_operated = it.changed == Changed::Operated;
        hold(
            of_the_box == 0 || is_operated,
            "a site revision never has a setting of the box",
        );
        hold(
            of_the_box == 0 || !it.personal,
            "nobody has a setting of the box for themselves",
        );
        let is_new = |(index, scope)| !it.scopes[..index].contains(scope);
        hold(
            it.scopes.iter().enumerate().all(is_new),
            "it has a scope twice",
        );
        let is_marked_twice = it.always_an_authority_change && it.group.is_a_safety_group();
        hold(
            !is_marked_twice,
            "its group makes every change an authority change anyway",
        );
        let note = it.owning_note.strip_prefix("docs/design/");
        let is_a_note = note.is_some_and(|it| it.len() > 3 && it.ends_with(".md"));
        hold(is_a_note, "no design note explains it");
        let is_a_count = matches!(it.value, ValueType::Count(_));
        hold(
            is_a_count || it.unit.is_none(),
            "it has no figure that could have a physical unit",
        );
        match it.value {
            ValueType::Duration(figure) => {
                let is_whole = |it| value::is_in_whole_ms(it);
                of_a_figure(it, &figure, is_whole, &mut hold);
            }
            ValueType::Count(figure) => of_a_figure(it, &figure, |_| true, &mut hold),
            ValueType::Text(wording) => {
                hold(wording.takes(wording.default), "the default is outside")
            }
        }
    }
    faults
}

fn of_a_figure<V: Copy + PartialOrd>(
    declared: &Declaration,
    figure: &Figure<V>,
    is_whole: impl Fn(V) -> bool,
    hold: &mut impl FnMut(bool, &'static str),
) {
    let Figure {
        default,
        lowest,
        highest,
        fixed_floor,
        narrower,
    } = *figure;
    let mut all = vec![default, lowest, highest];
    hold(lowest < highest, "the bounds are the wrong way round");
    hold(
        lowest <= default && default <= highest,
        "the default is outside",
    );
    match fixed_floor {
        Some(FixedFloor::Lowest(floor)) => {
            all.push(floor);
            hold(floor <= lowest, "the bounds go past the fixed floor");
        }
        Some(FixedFloor::Highest(floor)) => {
            all.push(floor);
            hold(highest <= floor, "the bounds go past the fixed floor");
        }
        None => {}
    }
    let is_for_parts = declared.scopes.contains(&Scope::Part);
    hold(
        narrower.is_empty() || is_for_parts,
        "it is never set for a part",
    );
    for (index, own) in narrower.iter().enumerate() {
        all.extend([own.lowest, own.highest]);
        hold(
            own.lowest < own.highest,
            "the bounds of a part are the wrong way round",
        );
        let is_tighter = lowest <= own.lowest && own.highest <= highest;
        hold(is_tighter, "the bounds of a part are wider");
        let is_the_same = own.lowest == lowest && own.highest == highest;
        hold(!is_the_same, "the bounds of a part are no tighter");
        let has_the_default = own.lowest <= default && default <= own.highest;
        hold(
            has_the_default,
            "the default is outside of the bounds of a part",
        );
        let is_first = narrower[..index].iter().all(|other| other.part != own.part);
        hold(is_first, "a part is there twice");
        hold(
            !own.reason.is_empty(),
            "the bounds of a part have no reason",
        );
    }
    hold(
        all.into_iter().all(is_whole),
        "a duration has a fraction of a millisecond",
    );
}

/// Two words or more, each of small letters and digits with a letter first, and with single `_` inside.
fn is_a_key(key: &str) -> bool {
    let is_a_word = |word: &str| {
        let is_plain = |it: char| it.is_ascii_lowercase() || it.is_ascii_digit();
        let is_piece = |it: &str| !it.is_empty() && it.chars().all(is_plain);
        word.starts_with(|it: char| it.is_ascii_lowercase()) && word.split('_').all(is_piece)
    };
    key.contains('.') && key.split('.').all(is_a_word)
}

#[test]
fn no_setting_of_the_register_breaks_a_rule() {
    assert_eq!(faults(ALL), []);
}

/// Each case is one step away from a declaration that is right, so each rule is held by a case that nothing else refuses.
#[test]
fn a_declaration_that_breaks_a_rule_is_found_by_that_rule_alone() {
    let count = |figure| Declaration {
        value: ValueType::Count(figure),
        ..DOORS
    };
    let narrower = |narrower| count(Figure { narrower, ..COUNT });
    let floor = |floor| {
        count(Figure {
            fixed_floor: Some(floor),
            ..COUNT
        })
    };
    let long = |figure| Declaration {
        value: ValueType::Duration(figure),
        ..DOORS
    };
    let second = Duration::from_secs(1);
    let time = Figure {
        default: 5 * second,
        lowest: 3 * second,
        highest: 9 * second,
        fixed_floor: Some(FixedFloor::Lowest(second)),
        narrower: &[],
    };
    let bit = Duration::from_micros(1);
    let text = |default| {
        let characters = Characters::OfAZoneName;
        let value = ValueType::Text(Wording {
            default,
            longest: 3,
            characters,
        });
        Declaration { value, ..DOORS }
    };
    for right in [
        DOORS,
        Declaration {
            key: "example.back_doors_2",
            ..DOORS
        },
        Declaration {
            scopes: &[Scope::Site],
            changed: Changed::Configured,
            personal: true,
            ..DOORS
        },
        narrower(&[TIGHTER]),
        floor(FixedFloor::Lowest(3)),
        floor(FixedFloor::Highest(9)),
        count(Figure {
            default: 3,
            ..COUNT
        }),
        count(Figure {
            default: 9,
            ..COUNT
        }),
        long(time),
        text("UTC"),
        Declaration {
            unit: Some("DEG_C"),
            ..DOORS
        },
        Declaration {
            scopes: &[Scope::Site, Scope::Deployment],
            ..DOORS
        },
    ] {
        assert_eq!(faults(&[&right]), [], "{right:?}");
    }

    let (key, box_and_site) = (
        "the key is not words with dots between them",
        &[Scope::Part, Scope::Site],
    );
    let floor_inside = "the bounds go past the fixed floor";
    let fraction = "a duration has a fraction of a millisecond";
    let no_note = "no design note explains it";
    for (wrong, fault) in [
        (
            Declaration {
                key: "doors",
                ..DOORS
            },
            key,
        ),
        (Declaration { key: "", ..DOORS }, key),
        (
            Declaration {
                key: "example..doors",
                ..DOORS
            },
            key,
        ),
        (
            Declaration {
                key: "example.Doors",
                ..DOORS
            },
            key,
        ),
        (
            Declaration {
                key: "example.back doors",
                ..DOORS
            },
            key,
        ),
        (
            Declaration {
                key: "example.2_doors",
                ..DOORS
            },
            key,
        ),
        (
            Declaration {
                key: "example.doors_",
                ..DOORS
            },
            key,
        ),
        (
            Declaration {
                key: "example.back__doors",
                ..DOORS
            },
            key,
        ),
        (
            Declaration {
                changed: Changed::Configured,
                ..DOORS
            },
            "a site revision never has a setting of the box",
        ),
        (
            Declaration {
                personal: true,
                ..DOORS
            },
            "nobody has a setting of the box for themselves",
        ),
        (
            Declaration {
                scopes: &[],
                ..DOORS
            },
            "it can be set nowhere",
        ),
        (
            Declaration {
                scopes: box_and_site,
                ..DOORS
            },
            "it has scopes of the box and of the site",
        ),
        (
            Declaration {
                scopes: &[Scope::Node, Scope::Node],
                ..DOORS
            },
            "it has a scope twice",
        ),
        (
            Declaration {
                always_an_authority_change: true,
                ..DOORS
            },
            "its group makes every change an authority change anyway",
        ),
        (
            Declaration {
                owning_note: "",
                ..DOORS
            },
            no_note,
        ),
        (
            Declaration {
                owning_note: "docs/design/.md",
                ..DOORS
            },
            no_note,
        ),
        (
            Declaration {
                owning_note: "settings-and-rights.md",
                ..DOORS
            },
            no_note,
        ),
        (
            Declaration {
                unit: Some("DEG_C"),
                ..long(time)
            },
            "it has no figure that could have a physical unit",
        ),
        (text("Etc/UTC"), "the default is outside"),
        (text("U C"), "the default is outside"),
        (
            count(Figure {
                default: 2,
                ..COUNT
            }),
            "the default is outside",
        ),
        (
            count(Figure {
                default: 10,
                ..COUNT
            }),
            "the default is outside",
        ),
        (floor(FixedFloor::Lowest(4)), floor_inside),
        (floor(FixedFloor::Highest(8)), floor_inside),
        (
            Declaration {
                scopes: &[Scope::Site],
                ..narrower(&[TIGHTER])
            },
            "it is never set for a part",
        ),
        (
            narrower(&[Narrower {
                lowest: 2,
                ..TIGHTER
            }]),
            "the bounds of a part are wider",
        ),
        (
            narrower(&[Narrower {
                highest: 10,
                ..TIGHTER
            }]),
            "the bounds of a part are wider",
        ),
        (
            narrower(&[Narrower {
                lowest: 3,
                highest: 9,
                ..TIGHTER
            }]),
            "the bounds of a part are no tighter",
        ),
        (
            narrower(&[Narrower {
                lowest: 6,
                ..TIGHTER
            }]),
            "the default is outside of the bounds of a part",
        ),
        (
            narrower(&[Narrower {
                highest: 4,
                lowest: 3,
                ..TIGHTER
            }]),
            "the default is outside of the bounds of a part",
        ),
        (narrower(&[TIGHTER, TIGHTER]), "a part is there twice"),
        (
            narrower(&[Narrower {
                reason: "",
                ..TIGHTER
            }]),
            "the bounds of a part have no reason",
        ),
        (
            long(Figure {
                default: 5 * second + bit,
                ..time
            }),
            fraction,
        ),
        (
            long(Figure {
                lowest: 3 * second + bit,
                ..time
            }),
            fraction,
        ),
        (
            long(Figure {
                highest: 9 * second + bit,
                ..time
            }),
            fraction,
        ),
        (
            long(Figure {
                fixed_floor: Some(FixedFloor::Lowest(second + bit)),
                ..time
            }),
            fraction,
        ),
    ] {
        assert_eq!(faults(&[&wrong]), [(wrong.key, fault)], "{wrong:?}");
    }
    // With the bounds the wrong way round, no default can be right.
    let turned = count(Figure {
        lowest: 9,
        highest: 3,
        ..COUNT
    });
    assert_eq!(
        faults(&[&turned])[0].1,
        "the bounds are the wrong way round"
    );
    let own = &[Narrower {
        lowest: 7,
        highest: 4,
        ..TIGHTER
    }];
    let faults_of_the_part = faults(&[&narrower(own)]);
    assert_eq!(
        faults_of_the_part[0].1,
        "the bounds of a part are the wrong way round"
    );
    // One key for two settings.
    let twice = faults(&[&DOORS, SITE_TIME_ZONE.declaration(), &DOORS]);
    assert_eq!(twice, [(DOORS.key, "another setting has this key")]);
}
