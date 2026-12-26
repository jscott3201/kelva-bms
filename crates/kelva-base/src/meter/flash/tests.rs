use super::*;
use crate::meter::LateStarts;

const LIVES: [Result<LifeUsed, Reason>; 5] = [
    Ok(LifeUsed::UpTo(10)),
    Ok(LifeUsed::UpTo(100)),
    Ok(LifeUsed::All),
    Err(Reason::NotSupported),
    Err(Reason::NotRead),
];

const SPARES: [Result<PreEndOfLife, Reason>; 5] = [
    Ok(PreEndOfLife::Normal),
    Ok(PreEndOfLife::Warning),
    Ok(PreEndOfLife::Urgent),
    Err(Reason::NotSupported),
    Err(Reason::NotRead),
];

/// The third and later ones of each kind say nothing of an end, and take nothing from one that does.
#[test]
fn one_figure_is_enough_for_a_device_that_is_near_its_end_whatever_the_others_say() {
    let mut near = 0;
    for (a, life_a) in LIVES.into_iter().enumerate() {
        for (b, life_b) in LIVES.into_iter().enumerate() {
            for (spare, pre_end_of_life) in SPARES.into_iter().enumerate() {
                let wear = Wear {
                    since_boot: Duration::ZERO,
                    life_a,
                    life_b,
                    pre_end_of_life,
                };
                let expected = a == 2 || b == 2 || spare == 1 || spare == 2;
                assert_eq!(wear.is_near_its_end(), expected, "{wear:?}");
                near += usize::from(expected);
            }
        }
    }
    assert_eq!(near, 125 - 4 * 4 * 3);
}

#[test]
fn each_figure_and_each_histogram_has_its_words() {
    let lives = [LifeUsed::UpTo(20), LifeUsed::All].map(|it| it.to_string());
    assert_eq!(lives, ["up to 20 %", "all"]);
    let spares = SPARES.into_iter().flatten().map(|it| it.to_string());
    assert!(spares.eq(["normal", "warning", "urgent"]));
    let mut late = LateStarts {
        thread: "kelva-scan-0".to_owned(),
        within: vec![(1, 3_599), (5, 1)],
        later: 2,
    };
    assert_eq!(late.to_string(), "3599 up to 1 %, 1 up to 5 %, 2 later");
    late.within.clear();
    assert_eq!(late.to_string(), "2 later");
}
