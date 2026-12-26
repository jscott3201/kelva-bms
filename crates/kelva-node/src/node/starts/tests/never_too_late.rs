//! That three starts within an hour of true time are flagged, whatever a site does to its box, its clock and its disk.

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

use super::*;

/// One run of the node, and what comes after it.
#[derive(Clone, Debug)]
struct Run {
    /// How long it is from the start and from each entry to the next one, and at last to the end.
    entries: Vec<Duration>,
    stops: bool,
    /// How long the box is off after it, and then how long it is on before the next start.
    is_off: Option<Duration>,
    until_the_next: Duration,
    /// By how many hours somebody sets the time of day in the middle of the run.
    set_by: Option<i8>,
    damage: Damage,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Damage {
    None,
    OfTheStart,
    OfTheLastEntry,
    TheStartIsGone,
}

/// Often a few minutes, so that many starts are near an hour apart.
fn time() -> impl Strategy<Value = Duration> {
    let minutes = (0..25_u32).prop_map(|minutes| minutes * MINUTE);
    let any = (0..4 * 3600_u64).prop_map(Duration::from_secs);
    let exact = select(vec![AN_HOUR / 2, AN_HOUR, AN_HOUR + A_MOMENT, 7 * DAY]);
    prop_oneof![8 => minutes, 1 => any, 1 => exact]
}

fn run() -> impl Strategy<Value = Run> {
    use Damage::{None as Nothing, OfTheLastEntry, OfTheStart, TheStartIsGone};
    let damage = select(vec![
        Nothing,
        Nothing,
        Nothing,
        OfTheStart,
        OfTheLastEntry,
        TheStartIsGone,
    ]);
    let set_by = proptest::option::weighted(0.3, -30..30_i8);
    let parts = (
        vec(time(), 1..4),
        any::<bool>(),
        proptest::option::of(time()),
        time(),
        set_by,
        damage,
    );
    parts.prop_map(
        |(entries, stops, is_off, until_the_next, set_by, damage)| Run {
            entries,
            stops,
            is_off,
            until_the_next,
            set_by,
            damage,
        },
    )
}

/// What the journal has of these runs and of a start after them. Gives also the boot of each start.
fn lived(runs: &[Run]) -> (House, Vec<u32>) {
    let mut house = House::new();
    let (mut boots, mut damages) = (Vec::new(), Vec::new());
    let mut can_be_found = true;
    for run in runs {
        house.start();
        boots.push(house.boots);
        for (number, time) in run.entries.iter().enumerate() {
            if number > 0 {
                house.note();
            }
            if let (0, Some(hours)) = (number, run.set_by) {
                let by = AN_HOUR * u32::from(hours.unsigned_abs());
                let right = noon() + house.passed;
                let set = if hours < 0 { right - by } else { right + by };
                house.clock.set_civil(set);
            }
            house.wait(*time);
        }
        if run.stops {
            house.stop();
        }
        let (start, _) = *house.starts.last().unwrap();
        let last = house.last_entry();
        // The journal shows that the entry of a start is gone only when the start before it can be read, and when the run has
        // another entry.
        let damage = match run.damage {
            Damage::TheStartIsGone if !can_be_found || last == start => Damage::None,
            Damage::OfTheLastEntry if last == start => Damage::OfTheStart,
            damage => damage,
        };
        can_be_found = !matches!(damage, Damage::OfTheStart | Damage::TheStartIsGone);
        damages.push((damage, start, last));
        house.running = None;
        if let Some(time) = run.is_off {
            house.is_off(time);
        }
        house.wait(run.until_the_next);
    }
    house.start();
    boots.push(house.boots);
    for (damage, start, last) in damages {
        match damage {
            Damage::None => {}
            Damage::OfTheStart => house.damage(start),
            Damage::OfTheLastEntry => house.damage(last),
            Damage::TheStartIsGone => {
                house.tamper(&format!(
                    "DELETE FROM base_journal WHERE sequence = {start}"
                ));
            }
        }
    }
    (house, boots)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn three_starts_within_an_hour_of_true_time_are_flagged_and_no_start_of_the_hour_is_missing(
        runs in vec(run(), 0..7),
    ) {
        let (house, boots) = lived(&runs);
        let now = house.passed;
        let within = house.starts.iter().filter(|(_, at)| now - *at <= AN_HOUR).count();
        let within = u32::try_from(within).unwrap();
        let found = house.look().unwrap();
        prop_assert!(!found.is_at_least);
        prop_assert!(found.within_an_hour >= within, "{found:?} {within}");
        prop_assert!(found.is_flagged || within < 3, "{found:?} {within}");
        prop_assert_eq!(found.is_flagged, found.within_an_hour >= 3);
        // Where nothing is damaged, the boot of the oldest one says how many reboots there were.
        if runs.iter().all(|run| run.damage == Damage::None) {
            let oldest = boots[boots.len() - found.within_an_hour as usize];
            prop_assert_eq!(found.across_reboots, house.boots - oldest);
            if found.across_reboots == 0 {
                prop_assert_eq!(found.within_an_hour, within);
            }
        }
    }
}
