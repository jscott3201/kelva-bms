//! That the clock is trusted for one of three reasons, for as long as each holds, and that a start of the process alone
//! changes nothing about it.

use kelva_base::cases::{Failure, Row, UnderTest, after, at_once, run};
use kelva_base::clock::{BootId, Clock, SimulatedClock};

use super::TrustReason::*;
use super::*;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

/// When every case begins.
fn noon() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// This many seconds after, or before.
fn off(time: SystemTime, seconds: i64) -> SystemTime {
    let by = Duration::from_secs(seconds.unsigned_abs());
    if seconds < 0 { time - by } else { time + by }
}

/// The node, with a journal that takes every entry.
struct Node {
    judge: Judge,
    clock: Clock,
    boot: BootId,
    disk: Disk,
}

#[derive(Clone, Default)]
struct Disk {
    build_date: Option<SystemTime>,
    /// What the journal has of the clock, with the boot of it.
    of_the_clock: Option<(BootId, Known)>,
    /// The boot and the time of the newest entry of any kind.
    newest: Vec<(BootId, SystemTime)>,
}

/// What the system says until a row changes it.
struct System {
    kernel: Kernel,
    /// How many seconds the chip is ahead of the system clock.
    chip: Result<i64, Chip>,
    /// Whether the journal gets an entry that has nothing to do with the clock.
    has_other_entry: bool,
}

impl Default for System {
    fn default() -> Self {
        Self {
            kernel: Kernel::NotSynchronised,
            chip: Err(Chip::None),
            has_other_entry: false,
        }
    }
}

/// How the clock stands, and by how many seconds it was stepped and why.
#[derive(Debug, PartialEq)]
struct Is(TrustReason, BootWait, Option<(i64, StepReason)>);

const fn is(reason: TrustReason, wait: BootWait) -> Is {
    Is(reason, wait, None)
}

const fn stepped(by: i64, why: StepReason, reason: TrustReason, wait: BootWait) -> Is {
    Is(reason, wait, Some((by, why)))
}

impl UnderTest for Node {
    type Stored = Disk;
    type Inputs = System;
    type Output = Is;

    fn start(disk: Disk, clock: Clock, boot: BootId) -> Self {
        let earlier = disk.newest.iter().rev().find(|(of, _)| *of != boot);
        let facts = Facts {
            build_date: disk.build_date,
            newest: earlier.map_or(Newest::None, |(_, at)| Newest::At(*at)),
        };
        let known = disk.of_the_clock.as_ref().filter(|(of, _)| *of == boot);
        Self {
            judge: Judge::new(facts, known.map(|(_, known)| *known), clock.now().into()),
            clock,
            boot,
            disk,
        }
    }

    fn stop(self) -> Disk {
        self.disk
    }

    fn step(&mut self, system: &mut System) -> Option<Is> {
        let now = Clocks::from(self.clock.now());
        // It is shown every time, also when it is not to be looked at.
        let chip = system.chip.map_or_else(
            |none| none,
            |ahead| Chip::Tells {
                chip: off(now.civil, ahead),
                system: now.civil,
            },
        );
        let kernel = system.kernel;
        let found = self.judge.look(Seen { now, kernel, chip });
        let is_changed = found.before != Some(found.now.state);
        if is_changed || found.step.is_some() {
            let stored = self.disk.of_the_clock.take();
            let stored = match stored.filter(|(of, _)| *of == self.boot) {
                Some((_, stored)) if !is_changed => {
                    stored.stepped(now, found.now.state.is_trusted())
                }
                _ => found.now,
            };
            self.disk.of_the_clock = Some((self.boot.clone(), stored));
            self.disk.newest.push((self.boot.clone(), now.civil));
        }
        if std::mem::take(&mut system.has_other_entry) {
            self.disk.newest.push((self.boot.clone(), now.civil));
        }
        let ClockState { reason, wait } = found.now.state;
        let step = found.step.map(|(step, why)| {
            let by = i64::try_from(step.by.as_secs()).unwrap();
            (if step.is_forward { by } else { -by }, why)
        });
        Some(Is(reason, wait, step))
    }
}

fn kernel(says: Kernel) -> impl FnOnce(&mut System) {
    move |system| system.kernel = says
}

/// Synchronised, and off by no more than this many milliseconds.
fn within(error_ms: u64) -> impl FnOnce(&mut System) {
    kernel(Kernel::Synchronised(Duration::from_millis(error_ms)))
}

fn alone(system: &mut System) {
    system.kernel = Kernel::NotSynchronised;
}

fn chip_ahead(seconds: i64) -> impl FnOnce(&mut System) {
    move |system| system.chip = Ok(seconds)
}

fn chip_is(chip: Chip) -> impl FnOnce(&mut System) {
    move |system| system.chip = Err(chip)
}

fn something_happens(system: &mut System) {
    system.has_other_entry = true;
}

/// A case of a build of the day before.
fn case(rows: impl IntoIterator<Item = Row<System, Is>>) -> Result<(), Failure> {
    let disk = Disk {
        build_date: Some(noon() - DAY),
        ..Disk::default()
    };
    run::<Node>(noon(), disk, rows)
}

use BootWait::{Trusted, Untrusted, Waiting};
use StepReason::{ClockSet, FirstSynchronisation, WhileTheNodeWasDown};

#[test]
fn a_clock_is_trusted_from_its_first_synchronisation_on_and_the_wait_ends_with_it()
-> Result<(), Failure> {
    case([
        at_once().expect(is(NoBatteryBackedClock, Waiting)),
        after(19 * SECOND).expect(is(NoBatteryBackedClock, Waiting)),
        after(SECOND)
            .set_civil(noon() + 3 * HOUR)
            .set(within(40))
            .expect(stepped(10_780, FirstSynchronisation, Synchronised, Trusted)),
        after(HOUR).expect(is(Synchronised, Trusted)),
    ])
}

#[test]
fn a_step_is_seen_either_way_and_one_of_two_seconds_or_a_late_look_is_none() -> Result<(), Failure>
{
    case([
        at_once().set(within(40)).expect(is(Synchronised, Trusted)),
        after(SECOND)
            .set_civil(noon() + 3 * SECOND)
            .expect(is(Synchronised, Trusted))
            .because("two seconds are not more than two"),
        after(SECOND).set_civil(noon() + 7 * SECOND).expect(stepped(
            3,
            ClockSet,
            Synchronised,
            Trusted,
        )),
        after(SECOND).set_civil(noon() - HOUR).expect(stepped(
            -3608,
            ClockSet,
            Synchronised,
            Trusted,
        )),
        after(5 * HOUR).expect(is(Synchronised, Trusted)),
    ])
}

/// The kernel adds half a millisecond of possible error a second, and a time service can ask every 34 minutes.
#[test]
fn an_error_of_a_healthy_time_service_keeps_the_trust_and_one_past_five_seconds_only_the_reason()
-> Result<(), Failure> {
    case([
        at_once()
            .set(within(5001))
            .expect(is(ErrorTooLarge, Waiting)),
        after(SECOND)
            .set(within(1100))
            .expect(is(Synchronised, Trusted)),
        after(HOUR)
            .set(within(5000))
            .expect(is(Synchronised, Trusted)),
        after(SECOND).set(within(5001)).expect(is(Kept, Trusted)),
        after(SECOND)
            .set(within(10))
            .expect(is(Synchronised, Trusted)),
    ])
}

/// Nothing else is the cause then, whatever was wrong before.
#[test]
fn a_synchronised_clock_that_can_be_too_far_off_says_so_when_nothing_else_speaks_for_it()
-> Result<(), Failure> {
    let begins = |chip| {
        at_once()
            .set(within(60_000))
            .set(chip_is(Chip::Unreadable))
            .expect(chip)
    };
    case([
        begins(is(ChipUnreadable, Waiting)).because("the chip may still answer"),
        after(SECOND)
            .set(chip_ahead(0))
            .expect(is(BatteryBackedClock, Trusted)),
        after(SECOND).set_civil(noon() + HOUR).expect(stepped(
            3598,
            ClockSet,
            ErrorTooLarge,
            Trusted,
        )),
    ])?;
    case([
        begins(is(ChipUnreadable, Waiting)),
        after(120 * SECOND).expect(is(ErrorTooLarge, Untrusted)),
        after(SECOND)
            .set(chip_ahead(0))
            .restart()
            .expect(is(ErrorTooLarge, Untrusted)),
        after(SECOND)
            .set(alone)
            .expect(is(NotSynchronised, Untrusted)),
        after(SECOND)
            .set(within(5001))
            .expect(is(ErrorTooLarge, Untrusted)),
        after(SECOND)
            .set(within(5000))
            .expect(is(Synchronised, Untrusted)),
        after(8 * DAY)
            .set(within(5001))
            .expect(is(ErrorTooLarge, Untrusted)),
    ])
}

#[test]
fn a_clock_that_lost_its_server_is_trusted_for_seven_days_and_no_longer() -> Result<(), Failure> {
    case([
        at_once().set(within(10)).expect(is(Synchronised, Trusted)),
        after(HOUR).expect(is(Synchronised, Trusted)),
        after(SECOND).set(alone).expect(is(Kept, Trusted)),
        after(7 * DAY - SECOND).expect(is(Kept, Trusted)),
        after(SECOND).expect(is(TooLongAgo, Trusted)),
        after(SECOND)
            .set(within(10))
            .expect(is(Synchronised, Trusted)),
    ])
}

/// Each time the clock is put back by two seconds, which is no step.
#[test]
fn the_seven_days_are_counted_by_the_boot_clock() -> Result<(), Failure> {
    case([
        at_once().set(within(10)).expect(is(Synchronised, Trusted)),
        after(7 * DAY)
            .set(alone)
            .set_civil(noon() + 7 * DAY - 2 * SECOND)
            .expect(is(Kept, Trusted)),
        after(SECOND)
            .set_civil(noon() + 7 * DAY - 3 * SECOND)
            .expect(is(TooLongAgo, Trusted)),
    ])
}

#[test]
fn a_step_ends_the_trust_in_a_clock_that_runs_free_until_it_is_synchronised_again()
-> Result<(), Failure> {
    for (by, civil) in [(60, noon() + 122 * SECOND), (-60, noon() + 2 * SECOND)] {
        case([
            at_once().set(within(10)).expect(is(Synchronised, Trusted)),
            after(MINUTE).set(alone).expect(is(Kept, Trusted)),
            after(2 * SECOND)
                .set_civil(civil)
                .expect(stepped(by, ClockSet, Stepped, Trusted)),
            after(DAY).expect(is(Stepped, Trusted)),
            after(DAY).restart().expect(is(Stepped, Trusted)),
            after(SECOND)
                .set(within(10))
                .expect(is(Synchronised, Trusted)),
            after(SECOND).set(alone).expect(is(Kept, Trusted)),
        ])?;
    }
    Ok(())
}

#[test]
fn a_restart_of_the_process_goes_on_from_what_held_and_sees_a_step_in_between()
-> Result<(), Failure> {
    let begin = || {
        [
            at_once().set(within(10)).expect(is(Synchronised, Trusted)),
            after(MINUTE).set(alone).expect(is(Kept, Trusted)),
        ]
    };
    case(begin().into_iter().chain([
        after(6 * DAY).restart().expect(is(Kept, Trusted)),
        after(DAY - MINUTE).restart().expect(is(Kept, Trusted)),
        after(SECOND).expect(is(TooLongAgo, Trusted)),
    ]))?;
    case(
        begin().into_iter().chain([
            after(10 * SECOND)
                .restart()
                .set_civil(noon())
                .expect(stepped(-70, WhileTheNodeWasDown, Stepped, Trusted)),
            after(SECOND).expect(is(Stepped, Trusted)),
        ]),
    )
}

/// A healthy one has the time of its chip, and nobody waits then.
#[test]
fn a_battery_backed_clock_is_trusted_at_once_until_the_first_synchronisation_or_a_step()
-> Result<(), Failure> {
    let begins = || {
        at_once()
            .set(chip_ahead(0))
            .expect(is(BatteryBackedClock, Trusted))
    };
    case([
        begins(),
        after(300 * DAY)
            .set(chip_ahead(-1000))
            .expect(is(BatteryBackedClock, Trusted)),
        after(DAY).restart().expect(is(BatteryBackedClock, Trusted)),
        after(SECOND)
            .set(within(10))
            .expect(is(Synchronised, Trusted)),
        after(SECOND).set(alone).expect(is(Kept, Trusted)),
        after(8 * DAY)
            .expect(is(TooLongAgo, Trusted))
            .because("the chip counts no more"),
        after(SECOND).restart().expect(is(TooLongAgo, Trusted)),
    ])?;
    case([
        begins(),
        after(SECOND)
            .set_civil(noon() + HOUR)
            .expect(stepped(3599, ClockSet, Stepped, Trusted)),
        after(SECOND)
            .set(chip_ahead(0))
            .restart()
            .expect(is(Stepped, Trusted)),
        after(MINUTE)
            .set(chip_ahead(0))
            .power_returns()
            .expect(is(BatteryBackedClock, Trusted)),
    ])
}

/// Forty parts in a million are two minutes in 35 days, and Linux takes the time of the chip at the boot.
#[test]
fn a_month_of_drift_leaves_the_trust_in_a_chip_that_is_slow_or_fast_across_a_reboot()
-> Result<(), Failure> {
    for off_for in [MINUTE, 2 * DAY] {
        for drift in [-121, 121] {
            let boots = off(noon() + 35 * DAY + off_for, drift);
            case([
                at_once()
                    .set(chip_ahead(0))
                    .expect(is(BatteryBackedClock, Trusted)),
                after(35 * DAY)
                    .set(something_happens)
                    .expect(is(BatteryBackedClock, Trusted)),
                after(off_for)
                    .power_returns()
                    .set_civil(boots)
                    .expect(is(BatteryBackedClock, Trusted)),
            ])?;
        }
    }
    Ok(())
}

/// Without its battery the chip begins anew, and the time service sets the system clock to the last time that it saved. That
/// is a minute before the power went, and it was away for two days.
#[test]
fn a_chip_that_lost_its_power_is_found_out_by_its_own_time() -> Result<(), Failure> {
    let since_1970 = i64::try_from(
        (noon() + DAY)
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap();
    case([
        at_once().set(within(10)).expect(is(Synchronised, Trusted)),
        after(DAY)
            .set(something_happens)
            .expect(is(Synchronised, Trusted)),
        after(2 * DAY)
            .power_returns()
            .set(alone)
            .set(chip_ahead(60 - since_1970))
            .set_civil(noon() + DAY - MINUTE)
            .expect(is(ChipDiffers, Waiting)),
        after(2 * MINUTE).expect(is(ChipDiffers, Untrusted)),
    ])
}

#[test]
fn a_no_stays_a_no_for_this_boot_whatever_somebody_sets_by_hand() -> Result<(), Failure> {
    case([
        at_once()
            .set(chip_ahead(-7200))
            .expect(is(ChipDiffers, Waiting)),
        after(HOUR)
            .set(chip_ahead(0))
            .expect(is(ChipDiffers, Untrusted)),
        after(SECOND)
            .restart()
            .set_civil(noon() + 3 * HOUR)
            .expect(stepped(7199, WhileTheNodeWasDown, ChipDiffers, Untrusted)),
        after(SECOND).restart().expect(is(ChipDiffers, Untrusted)),
        after(MINUTE)
            .power_returns()
            .expect(is(BatteryBackedClock, Trusted)),
    ])
}

#[test]
fn a_chip_that_does_not_answer_is_asked_again_during_the_wait_and_not_after_it()
-> Result<(), Failure> {
    let begins = || {
        at_once()
            .set(chip_is(Chip::Unreadable))
            .expect(is(ChipUnreadable, Waiting))
    };
    case([
        begins(),
        after(SECOND).expect(is(ChipUnreadable, Waiting)),
        after(118 * SECOND)
            .set(chip_ahead(5))
            .expect(is(BatteryBackedClock, Trusted)),
    ])?;
    case([
        begins(),
        after(SECOND)
            .restart()
            .set(chip_ahead(5))
            .expect(is(BatteryBackedClock, Trusted)),
    ])?;
    case([
        begins(),
        after(SECOND)
            .set(chip_ahead(0))
            .set_civil(noon() + HOUR)
            .expect(stepped(3599, ClockSet, Stepped, Waiting)),
    ])?;
    case([
        begins(),
        after(120 * SECOND)
            .set(chip_ahead(5))
            .expect(is(ChipUnreadable, Untrusted)),
        after(SECOND).expect(is(ChipUnreadable, Untrusted)),
        after(SECOND)
            .restart()
            .expect(is(ChipUnreadable, Untrusted)),
        after(SECOND)
            .set(within(10))
            .expect(is(Synchronised, Untrusted)),
    ])
}

/// The two minutes begin with the first look of the boot, whoever looks later.
#[test]
fn the_wait_ends_after_two_minutes_and_a_restart_inside_it_begins_none() -> Result<(), Failure> {
    case([
        at_once().expect(is(NoBatteryBackedClock, Waiting)),
        after(MINUTE)
            .restart()
            .expect(is(NoBatteryBackedClock, Waiting)),
        after(59 * SECOND).expect(is(NoBatteryBackedClock, Waiting)),
        after(SECOND).expect(is(NoBatteryBackedClock, Untrusted)),
        after(SECOND)
            .restart()
            .expect(is(NoBatteryBackedClock, Untrusted)),
        after(MINUTE)
            .power_returns()
            .expect(is(NoBatteryBackedClock, Waiting)),
        after(3 * MINUTE)
            .restart()
            .expect(is(NoBatteryBackedClock, Untrusted)),
    ])
}

#[test]
fn a_system_that_cannot_say_is_untrusted_at_once_and_nobody_waits() -> Result<(), Failure> {
    case([
        at_once()
            .set(kernel(Kernel::CannotSay))
            .set(chip_ahead(0))
            .expect(is(CannotSay, Untrusted)),
        after(SECOND)
            .set(alone)
            .expect(is(NotSynchronised, Untrusted)),
        after(SECOND)
            .set(within(10))
            .expect(is(Synchronised, Untrusted)),
        after(SECOND)
            .set(kernel(Kernel::CannotSay))
            .expect(is(CannotSay, Untrusted)),
        after(SECOND)
            .set(alone)
            .expect(is(NotSynchronised, Untrusted))
            .because("nobody knows what became of the clock in between"),
    ])
}

/// Whoever reads a chip can hang on it, so nobody reads one whose answer changes nothing.
#[test]
fn a_chip_is_asked_until_it_has_answered_in_the_wait_and_only_when_nothing_else_speaks() {
    let none = Facts {
        build_date: None,
        newest: Newest::None,
    };
    let now = Clocks::from(SimulatedClock::starting_at(noon()).clock().now());
    let synchronised = Kernel::Synchronised(SECOND);
    let begins = || Judge::new(none, None, now);
    assert!(begins().wants_the_chip(Kernel::NotSynchronised, now.boot));
    assert!(begins().wants_the_chip(Kernel::Synchronised(6 * SECOND), now.boot));
    assert!(!begins().wants_the_chip(synchronised, now.boot));
    assert!(!begins().wants_the_chip(Kernel::CannotSay, now.boot));
    for (chip, still) in [(Chip::Unreadable, true), (Chip::None, false)] {
        let mut judge = begins();
        let kernel = Kernel::NotSynchronised;
        judge.look(Seen { now, kernel, chip });
        assert_eq!(judge.wants_the_chip(kernel, now.boot), still);
        let over = now.boot.saturating_add(2 * MINUTE);
        assert!(!judge.wants_the_chip(kernel, over));
    }
}

/// The answer for a chip and a system clock that are this many seconds from noon.
fn judged(chip: i64, system: i64, build_date: Option<i64>, newest: Newest) -> TrustReason {
    let build_date = build_date.map(|build_date| off(noon(), build_date));
    let facts = Facts { build_date, newest };
    facts.judge(Chip::Tells {
        chip: off(noon(), chip),
        system: off(noon(), system),
    })
}

#[test]
fn the_chip_and_the_system_clock_may_be_half_an_hour_apart_either_way() {
    for (chip, expected) in [
        (0, BatteryBackedClock),
        (-29 * 60, BatteryBackedClock),
        (29 * 60, BatteryBackedClock),
        (-1800, BatteryBackedClock),
        (1800, BatteryBackedClock),
        (-1801, ChipDiffers),
        (1801, ChipDiffers),
        (-31 * 60, ChipDiffers),
        (31 * 60, ChipDiffers),
    ] {
        assert_eq!(
            judged(chip, 0, Some(-9000), Newest::None),
            expected,
            "{chip}"
        );
    }
}

/// An outage can be long, so there is no limit the other way.
#[test]
fn neither_clock_may_be_over_half_an_hour_before_the_newest_entry_of_an_earlier_boot() {
    let years = 5 * 366 * 24 * 3600;
    for (chip, system, expected) in [
        (years, years, BatteryBackedClock),
        (-29 * 60, -29 * 60, BatteryBackedClock),
        (-1800, 0, BatteryBackedClock),
        (0, -1800, BatteryBackedClock),
        (-1801, -1801, BeforeTheJournal),
        (-31 * 60, -5 * 60, BeforeTheJournal),
        (-5 * 60, -31 * 60, BeforeTheJournal),
        (-years, -years, BeforeTheJournal),
    ] {
        let build_date = Some(-2 * years);
        let found = judged(chip, system, build_date, Newest::At(noon()));
        assert_eq!(found, expected, "{chip} {system}");
    }
    assert_eq!(
        judged(0, 0, Some(-9000), Newest::Unreadable),
        JournalUnreadable
    );
}

#[test]
fn neither_clock_may_be_before_the_date_of_the_build_and_there_has_to_be_one() {
    for (chip, system, expected) in [
        (0, 0, BatteryBackedClock),
        (-1, 0, BeforeTheBuildDate),
        (0, -1, BeforeTheBuildDate),
    ] {
        let found = judged(chip, system, Some(0), Newest::None);
        assert_eq!(found, expected, "{chip} {system}");
    }
    assert_eq!(judged(0, 0, None, Newest::None), NoBuildDate);
}
