//! What a reader saw of one device, held against the plan. Here is neither a socket nor a clock.
//!
//! The device says how many changes it has made and begun ([`Counts`](crate::device::Counts)), and the plan says what
//! every point is after each number of them. A value is right when the plan has it after a number that is possible. No
//! time has a part in that, so a slow machine turns no right value into a wrong one. Possible is:
//!
//! - **for an answer,** from what was made before the request went out to what was begun when the answer was there;
//! - **for a notification,** from what an answer had proven when the subscription was asked for, or renewed, to what was
//!   begun when the notification was looked at.
//!
//! The same value comes again and again: a binary point has two. Of the times that an answer can be from, the earliest
//! is taken as proven, never the latest, which would make the next right value a wrong one.
//!
//! # What this does not find
//!
//! - A notification with an older value of the point, back to the last answer before the latest renewal. It need not be
//!   wrong: the value of now, which answers a subscription, is sent by another task of the server than the changes are,
//!   so a change can overtake it.
//! - A notification that comes twice, or that tells no change.
//!
//! What a point is at the end is certain, and by then its subscription has to have told it.

use std::collections::VecDeque;

use bacnet_types::error::Error;
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_load::mix::{Mix, ReadBy};
use kelva_bench_load::plan::Plan;

use crate::device::{object_id, on_the_wire};

#[cfg(test)]
mod tests;

/// One device, as a reader saw it.
#[derive(Debug)]
pub struct Seen {
    /// The changes that the points do not have yet.
    plan: Plan,
    /// How many they have.
    stepped: u64,
    points: Vec<Point>,
    /// The place in `points` of the first point of each class.
    first_of_class: Vec<usize>,
}

/// One point, as a reader saw it.
#[derive(Debug)]
pub struct Point {
    /// Its class, as a place in the mix.
    pub class: usize,
    /// Its object in the device.
    pub object: ObjectIdentifier,
    /// Whether it is read by subscription.
    pub is_cov: bool,
    /// How often its value was another one than the value before.
    pub changes: u64,
    /// What it was, each value with the number of the change that brought it. What nobody can see any more is gone.
    past: VecDeque<(u64, PropertyValue)>,
    /// The value that was seen last.
    last: Option<PropertyValue>,
    /// How often it was read, and what the device had made before the last time. A notification does not count.
    reads: (u64, u64),
    /// The earliest change that can have brought the value of the last answer.
    proven: u64,
    /// The same when a subscription was last asked for.
    asked: Option<u64>,
    /// Whether a notification with the value of the latest change came after that change was begun.
    is_told: bool,
    had_trouble: bool,
}

impl Point {
    /// Takes `value`, which the point has to have had after some number of changes from `from` to `to`. Gives the earliest
    /// change that can have brought it.
    fn takes(&mut self, value: &PropertyValue, from: u64, to: u64) -> Option<u64> {
        let ends = self.past.iter().skip(1).map(|next| next.0);
        let mut times = self.past.iter().zip(ends.chain([u64::MAX]));
        let earliest =
            times.find(|((begin, had), end)| *begin <= to && *end > from && had == value);
        let is_change = self.last.as_ref().is_some_and(|last| last != value);
        self.changes += u64::from(is_change);
        self.last = Some(value.clone());
        earliest.map(|((begin, _), _)| *begin)
    }

    /// The first trouble with a point is told and no other one, so that a run of a month has an end of them.
    fn trouble(&mut self, what: &str) -> Result<(), String> {
        let object = self.object;
        match std::mem::replace(&mut self.had_trouble, true) {
            true => Ok(()),
            false => Err(format!("{object}: {what}")),
        }
    }

    fn wrong(&mut self, value: &PropertyValue, from: u64, to: u64) -> Result<(), String> {
        // Cut and escaped, so that no terminal obeys it: what answers at an address need not be the device.
        let value: String = format!("{value:?}").chars().take(60).collect();
        self.trouble(&format!("the reader got {value}, which it was not from change {from} to change {to} of the device"))
    }
}

impl Seen {
    /// Nothing seen yet of the device `number` in a run with `seed`.
    ///
    /// # Errors
    ///
    /// A point has no object number, which no mix can have.
    pub fn nothing(mix: &Mix, seed: u32, number: u32) -> Result<Self, Error> {
        let plan = Plan::new(mix, seed, number);
        let (mut points, mut first_of_class) = (Vec::new(), Vec::new());
        for (class, point, value) in plan.values() {
            let of = &mix.classes()[class];
            if point == 0 {
                first_of_class.push(points.len());
            }
            points.push(Point {
                class,
                object: object_id(of.object, class, point)?,
                is_cov: of.read_by == ReadBy::Cov,
                changes: 0,
                past: [(0, on_the_wire(value))].into(),
                last: None,
                reads: (0, 0),
                proven: 0,
                asked: None,
                is_told: false,
                had_trouble: false,
            });
        }
        Ok(Self {
            plan,
            stepped: 0,
            points,
            first_of_class,
        })
    }

    /// Every point, those of the first class first.
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// Goes on in the plan until the points have all of the first `begun` changes.
    fn step_to(&mut self, begun: u64) {
        while self.stepped < begun
            && let Some(change) = self.plan.next()
        {
            self.stepped += 1;
            let place = self.first_of_class[change.class] + change.point as usize;
            let value = on_the_wire(change.value);
            let point = &mut self.points[place];
            point.past.push_back((self.stepped, value));
            point.is_told = false;
        }
    }

    /// The point `point` was read. `made` is what the device had made before the request, and `begun` what it had begun
    /// when the answer was there.
    ///
    /// # Errors
    ///
    /// The point was never `value` in that time. The text says so once for each point.
    pub fn read(
        &mut self,
        point: usize,
        value: &PropertyValue,
        made: u64,
        begun: u64,
    ) -> Result<(), String> {
        self.step_to(begun);
        let point = &mut self.points[point];
        point.reads = (point.reads.0 + 1, made);
        let Some(proven) = point.takes(value, made, begun) else {
            return point.wrong(value, made, begun);
        };
        point.proven = proven;
        // Every later request finds at least what was made before this one, and a notification can be a little older.
        let oldest = point.asked.map_or(made, |asked| asked.min(made));
        while point.past.get(1).is_some_and(|(next, _)| *next <= oldest) {
            point.past.pop_front();
        }
        Ok(())
    }

    /// A subscription to the point `point`, or its renewal, is about to be asked for.
    pub fn subscribes(&mut self, point: usize) {
        let point = &mut self.points[point];
        point.asked = Some(point.proven);
    }

    /// The subscription to the point `point` was not granted.
    ///
    /// # Errors
    ///
    /// Always, unless something was wrong with the point before.
    pub fn refused(&mut self, point: usize, why: &Error) -> Result<(), String> {
        self.points[point].trouble(&format!("the subscription is refused: {why}"))
    }

    /// A notification for the point `point` came. `begun` is what the device has begun by now.
    ///
    /// # Errors
    ///
    /// The point was not `value` since the subscription was asked for. The text says so once for each point.
    pub fn told(&mut self, point: usize, value: &PropertyValue, begun: u64) -> Result<(), String> {
        self.step_to(begun);
        let point = &mut self.points[point];
        point.is_told |= point.past.back().is_some_and(|latest| latest.1 == *value);
        let asked = point.asked.unwrap_or_default();
        match point.takes(value, asked, begun) {
            Some(_) => Ok(()),
            None => point.wrong(value, asked, begun),
        }
    }

    /// The points that were not read twice, or not after the last of `made` changes, which are all that there will be.
    pub fn unread(&self, made: u64) -> Vec<ObjectIdentifier> {
        let is_unread = |point: &&Point| point.reads.0 < 2 || point.reads.1 != made;
        self.points
            .iter()
            .filter(is_unread)
            .map(|it| it.object)
            .collect()
    }

    /// The points whose subscription did not tell what they are after `made` changes, which are all that there will be:
    /// a notification is still on its way, or the subscription went silent.
    pub fn silent(&mut self, made: u64) -> Vec<ObjectIdentifier> {
        self.step_to(made);
        let is_silent = |point: &&Point| point.is_cov && !point.is_told;
        self.points
            .iter()
            .filter(is_silent)
            .map(|it| it.object)
            .collect()
    }
}
