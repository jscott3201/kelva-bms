//! The plan: when each point of a device changes, and to what. It follows from the mix, the seed and the number of
//! the device alone.
//!
//! The changes of a point come at random, as those of a building do: each time between two of them is drawn from
//! an exponential distribution with the mean of its class. The arithmetic is of whole numbers, because a logarithm would
//! come from the library of the system, and two of those may differ in the last digit.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::time::Duration;

use crate::mix::{Class, Mix, ObjectKind, Value};

#[cfg(test)]
mod tests;

/// The longest run that a plan is for: 31 days, because the longest one that a release asks for has 30.
pub const LONGEST_RUN: Duration = Duration::from_secs(31 * 86_400);

/// One change of one point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    /// When it is due, from the beginning of the run, in whole microseconds.
    pub at: Duration,
    /// The class of the point, as a place in [`Mix::classes`].
    pub class: usize,
    /// The point, counted from 0 within its class.
    pub point: u32,
    /// What it changes to. It was something else before.
    pub value: Value,
}

/// The changes of one device in the order in which they are due, without an end.
#[derive(Clone, Debug)]
pub struct Plan {
    classes: Vec<Class>,
    points: Vec<Walk>,
    /// When each point changes next, in microseconds from the beginning, with its place in `points`. The soonest is on
    /// top.
    next: BinaryHeap<Reverse<(u64, usize)>>,
}

/// The walk of one point through its values.
#[derive(Clone, Debug)]
struct Walk {
    class: usize,
    point: u32,
    /// Its value, for [`Class::value`].
    place: u64,
    draws: Draws,
}

impl Plan {
    /// The plan of the device `device` in a run with `seed`.
    pub fn new(mix: &Mix, seed: u32, device: u32) -> Self {
        let classes = mix.classes().to_vec();
        let (mut points, mut next) = (Vec::new(), BinaryHeap::new());
        for (class, of) in classes.iter().enumerate() {
            for point in 0..of.points {
                let mut draws = Draws::of(seed, device, class, point);
                let place = draws.below(of.places());
                next.push(Reverse((draws.wait(mean(of)), points.len())));
                points.push(Walk {
                    class,
                    point,
                    place,
                    draws,
                });
            }
        }
        Self {
            classes,
            points,
            next,
        }
    }

    /// What every point is until its next change, with its class and its number: the points of the first class first.
    /// Before the first change it is what the device begins with.
    pub fn values(&self) -> impl Iterator<Item = (usize, u32, Value)> {
        let value = |walk: &Walk| self.classes[walk.class].value(walk.place);
        self.points
            .iter()
            .map(move |walk| (walk.class, walk.point, value(walk)))
    }

    /// How many changes of each class are due from here up to and including `until`, to hold against what was made.
    ///
    /// It works out every one of them, so `until` is a time that a run reaches, [`LONGEST_RUN`] at most. The times end
    /// after 584,000 years, and from there on this never returns.
    pub fn due_by(self, until: Duration) -> Vec<u64> {
        let mut due = vec![0; self.classes.len()];
        for change in self.take_while(|change| change.at <= until) {
            due[change.class] += 1;
        }
        due
    }
}

impl Iterator for Plan {
    type Item = Change;

    fn next(&mut self) -> Option<Change> {
        let Reverse((at, place)) = self.next.pop()?;
        let walk = &mut self.points[place];
        let class = &self.classes[walk.class];
        walk.step(class);
        let after = at.saturating_add(walk.draws.wait(mean(class)));
        self.next.push(Reverse((after, place)));
        Some(Change {
            at: Duration::from_micros(at),
            class: walk.class,
            point: walk.point,
            value: class.value(walk.place),
        })
    }
}

/// The mean time between two changes of a point, in microseconds.
fn mean(class: &Class) -> u64 {
    u64::from(class.change_every_seconds) * 1_000_000
}

impl Walk {
    /// Moves to the value above or below, at random, and at an end to the only one there is.
    fn step(&mut self, class: &Class) {
        let is_up = if class.object == ObjectKind::Accumulator || self.place == 0 {
            true
        } else if self.place + 1 == class.places() {
            false
        } else {
            self.draws.draw() >> 63 == 1
        };
        self.place = if is_up {
            self.place + 1
        } else {
            self.place - 1
        };
    }
}

/// Random numbers that a seed decides: SplitMix64, which is a few lines and the same everywhere.
#[derive(Clone, Debug)]
struct Draws(u64);

impl Draws {
    /// Those of one point. They are its own, so another point, another class or another device moves none of them.
    /// Neighbours have nothing in common, because each number is mixed before it is used. A mix has at most 500 points,
    /// so neither the class nor the point needs more than 16 bits.
    fn of(seed: u32, device: u32, class: usize, point: u32) -> Self {
        let place = (u64::from(device) << 32) | ((class as u64) << 16) | u64::from(point);
        Self(mixed(mixed(u64::from(seed)) ^ place))
    }

    fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mixed(self.0)
    }

    /// A number from 0 up to and without `end`.
    fn below(&mut self, end: u64) -> u64 {
        share(self.draw(), end)
    }

    /// A time from an exponential distribution with the mean `mean`, by von Neumann's comparison of uniform draws.
    /// Draws fall one after the other until one does not. When the fall had an odd length, its first draw is the
    /// part of a mean that is left. Otherwise the time is one mean longer, and it begins again.
    fn wait(&mut self, mean: u64) -> u64 {
        let mut whole = 0;
        loop {
            let first = self.draw();
            let (mut last, mut is_odd) = (first, true);
            loop {
                let draw = self.draw();
                if draw >= last {
                    break;
                }
                (last, is_odd) = (draw, !is_odd);
            }
            if is_odd {
                return whole + share(first, mean);
            }
            whole += mean;
        }
    }
}

/// `draw`, as a part of all that a draw can be, of `whole`.
fn share(draw: u64, whole: u64) -> u64 {
    ((u128::from(draw) * u128::from(whole)) >> 64) as u64
}

fn mixed(mut bits: u64) -> u64 {
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    bits ^ (bits >> 31)
}
