//! A table of a few points on a simulated clock.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::{Moment, SimulatedClock};
use kelva_base::id::PointId;
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::sample::{Observation, Value, Via};
use kelva_points::table::publishing::PublishedPoint;
use kelva_points::table::{Intake, LatestValues, Quality, Reading};
use kelva_points::text::FieldText;

/// The stale-after time of every point made here: three missed refreshes at 5 s.
pub const STALE_AFTER: Duration = Duration::from_secs(15);

/// The number of the start of the node that every table made here is for.
pub const START: u64 = 7;

pub const SECOND: Duration = Duration::from_secs(1);

pub const TEMPERATURE: Accepts = Accepts::Number {
    unit: Some(PointUnit {
        unit: Unit::DegreesCelsius,
        scale: Scale::Absolute,
    }),
    unit_is_stated: false,
    range: None,
};

/// An ordinary date for a clock to start at.
pub fn start() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// One id per number.
pub fn id(number: u8) -> PointId {
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// An enabled point with the id of this number.
pub fn point(number: u8, accepts: Accepts) -> Point {
    Point {
        id: id(number),
        name: FieldText::new("Supply air temperature"),
        accepts,
        stale_after: STALE_AFTER,
        enabled: true,
    }
}

/// A good answer to a poll, from a device that says nothing about the value.
pub fn polled(value: Value, arrived: Moment) -> Observation {
    Observation {
        value: Ok(value),
        unit_stated: false,
        flags: None,
        via: Via::Poll,
        arrived,
    }
}

/// A table, its two handles and the clock it runs on.
pub struct Table {
    pub clock: SimulatedClock,
    pub intake: Intake,
    pub latest: LatestValues,
}

impl Table {
    pub fn new(points: impl IntoIterator<Item = Point>) -> Self {
        Self::with_published(points, [])
    }

    pub fn with_published(
        points: impl IntoIterator<Item = Point>,
        published: impl IntoIterator<Item = PublishedPoint>,
    ) -> Self {
        let clock = SimulatedClock::starting_at(start());
        let intake = Intake::with_published(points, published, clock.clock(), START).unwrap();
        let latest = intake.latest_values();
        Self {
            clock,
            intake,
            latest,
        }
    }

    /// A table with the one point 1, a temperature without a declared range.
    pub fn with_temperature() -> Self {
        Self::new([point(1, TEMPERATURE)])
    }

    pub fn now(&self) -> Moment {
        self.clock.clock().now()
    }

    /// Point 1, read now.
    pub fn read(&self) -> Reading {
        self.latest.read(id(1)).unwrap()
    }

    pub fn quality(&self) -> Quality {
        self.read().quality()
    }

    /// A number that arrives now.
    pub fn number(&self, number: f64) -> Observation {
        polled(Value::Number(number), self.now())
    }

    /// Takes in an observation of point 1.
    pub fn take(&self, observation: Observation) {
        self.intake.take(id(1), observation).unwrap();
    }

    /// Takes in a value of point 1 that arrives now.
    pub fn take_value(&self, value: Value) {
        self.take(polled(value, self.now()));
    }

    /// Takes in a number for point 1 that arrives now.
    pub fn take_number(&self, number: f64) {
        self.take(self.number(number));
    }

    /// Marks point 1 down now.
    pub fn mark_down(&self, reason: &str) {
        self.intake
            .mark_down(id(1), FieldText::new(reason), self.now())
            .unwrap();
    }
}
