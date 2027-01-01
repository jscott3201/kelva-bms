//! What a collector does with an update for a point that a service of the node publishes.

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::id::PointId;
use kelva_base::supervision::{Fence, Heartbeat};
use kelva_drivers::contract::{self, Down, DownReason, Sample, Update};
use kelva_points::collection::{Collector, Counts};
use kelva_points::point::{Accepts, Kind, Point};
use kelva_points::sample::Value;
use kelva_points::table::publishing::{Declared, PublishedPoint, Publisher};
use kelva_points::table::{Intake, PointState};
use kelva_points::text::FieldText;

const SERVICE: Publisher = Publisher::new("device_health");

/// Such as when a driver is told to watch the wrong id.
#[test]
fn neither_a_reading_nor_a_down_mark_of_a_driver_comes_into_a_published_point_and_both_count() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
    let point = PointId::mint(UNIX_EPOCH, [1; 10]).unwrap();
    let published = PublishedPoint {
        publisher: SERVICE,
        point: Point {
            id: point,
            name: FieldText::new("Roof unit answers"),
            accepts: Accepts::Boolean,
            stale_after: Duration::from_secs(60),
            enabled: true,
        },
    };
    let intake = Intake::with_published([], [published], clock.clock(), 1).unwrap();
    let latest = intake.latest_values();
    let collector = Collector::new(intake.clone(), Heartbeat::default());
    let run = Fence::default();
    let declared = Declared {
        point,
        kind: Kind::Boolean,
        unit: None,
    };
    let handle = intake.publisher_handle(SERVICE, [declared], run.pass());
    let handle = handle.unwrap();

    let arrived = clock.clock().now();
    let on = Value::Boolean(true);
    handle.publish(point, Ok(on.clone()), arrived).unwrap();
    collector.take(Update::Sample(Sample {
        point,
        value: Ok(contract::Value::Boolean(false)),
        unit: Ok(None),
        flags: None,
        arrived,
        device_time: None,
        via: contract::Via::Poll,
    }));
    collector.take(Update::Down(Down {
        point,
        reason: DownReason::NoAnswer { missed: 3 },
        is_alone: false,
        at: arrived,
    }));
    let age = Duration::ZERO;
    let expected = PointState::Ok { value: &on, age };
    assert_eq!(latest.read(point).unwrap().state(), expected);
    let counts = Counts {
        unknown: 2,
        ..Counts::default()
    };
    assert_eq!(collector.counts(), counts);
}
