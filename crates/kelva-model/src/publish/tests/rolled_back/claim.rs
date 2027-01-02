//! What somebody has decided on the site is none of the site configuration, and no rollback touches it.

use std::collections::BTreeMap;

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::id::{DeviceId, PointId};
use kelva_base::supervision::{Calls, Heartbeat};
use kelva_drivers::contract::{
    DeviceIdentity, Levels, NotSent, Pending, PointAddress, ReleaseOrder, Report, StationAddress,
    Value as Held, WriteAnswer, WriteBlocked, WriteHalf, WriteOrder, WritePlace,
};
use kelva_points::command::{
    AskedEnd, Boot, ClaimState, CommandPath, CommandSettings, Commands, Level, LevelTable, Outcome,
    PersonName, RequestKey, WriteRequest, Writer as Asks,
};
use kelva_points::point::{Accepts, Point};
use kelva_points::sample;
use kelva_points::text::FieldText;
use rusqlite::types::ValueRef;

use super::*;

/// The command of a fan, on a device that does at once what it is asked. It outlives the node.
#[derive(Clone, Default)]
struct Fan {
    /// What the slot of the operator holds.
    slot: Arc<Mutex<Option<Held>>>,
    /// How often somebody has asked the device for anything but a look.
    asked: Arc<AtomicUsize>,
    calls: Calls,
}

fn place() -> WritePlace {
    WritePlace {
        device: id(1),
        identity: DeviceIdentity::Bacnet(1001),
        address: PointAddress::present_value(5, 1),
    }
}

impl Fan {
    fn levels(&self) -> Levels {
        let held = self.slot.lock().unwrap().clone();
        Levels {
            in_use: held.clone().map(|held| (8, Ok(held))).into_iter().collect(),
            present: Ok(held.unwrap_or(Held::Boolean(false))),
            read: Clock::system().now(),
        }
    }

    fn put(&self, value: Option<Held>) -> Pending<'static, Result<Report, NotSent>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let before = self.levels();
        *self.slot.lock().unwrap() = value;
        let after = Ok(self.levels());
        let (taken, answer) = (true, WriteAnswer::Accepted);
        let report = Report {
            before,
            taken,
            answer,
            after,
        };
        Box::pin(async { Ok(report) })
    }
}

impl WriteHalf for Fan {
    fn may_write(&self, _: DeviceId) -> Result<(), WriteBlocked> {
        Ok(())
    }

    fn may_release(&self, _: &WritePlace) -> Result<(), WriteBlocked> {
        Ok(())
    }

    fn losses(&self, _: DeviceId) -> u64 {
        0
    }

    fn in_flight(&self) -> Duration {
        Duration::from_secs(6)
    }

    fn calls(&self) -> Calls {
        self.calls.clone()
    }

    fn place_of(&self, _: PointId) -> Result<WritePlace, NotSent> {
        Ok(place())
    }

    fn place_named(&self, _: &str) -> Result<WritePlace, NotSent> {
        Ok(place())
    }

    fn address_of(&self, _: DeviceId) -> Option<StationAddress> {
        Some(StationAddress::Ip("127.0.0.2:47808".parse().unwrap()))
    }

    fn as_sent(&self, _: PointId, value: &Held) -> Result<Held, NotSent> {
        Ok(value.clone())
    }

    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.put(Some(order.value))
    }

    fn release(&self, _: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.put(None)
    }

    fn inspect(&self, _: WritePlace) -> Pending<'static, Result<Levels, NotSent>> {
        let levels = self.levels();
        Box::pin(async { Ok(levels) })
    }
}

/// The command path of the node, in the store that the site configuration is in.
fn commands(site: &Site, fan: &Fan) -> Commands {
    let grace = PersonName::new("Grace").unwrap();
    let settings = CommandSettings {
        table: LevelTable::shipped().confirmed(grace, std::time::UNIX_EPOCH),
        allowed: vec![Point {
            id: id(1),
            name: FieldText::new("Supply fan command"),
            accepts: Accepts::Boolean,
            stale_after: Duration::from_secs(15),
            enabled: true,
        }],
        boot: Boot {
            id: kelva_base::clock::BootId::new("first").unwrap(),
            clock: SimulatedTrust::untrusted().trust(),
        },
    };
    let store = Store::open(&site.folder.file()).unwrap();
    let (device, beats) = (Box::new(fan.clone()), Heartbeat::default());
    let opened = CommandPath::open(settings, device, &store, Clock::system(), beats);
    let (path, commands) = opened.unwrap();
    tokio::spawn(async move {
        path.run().await;
    });
    Commands::clone(&commands)
}

/// Every row of every table that is none of the site configuration, of its drafts or of the journal.
fn all_else(site: &Site) -> BTreeMap<String, Vec<String>> {
    let reader = Connection::open(site.folder.file()).unwrap();
    let names = "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'model_%' \
         AND name NOT LIKE 'base_journal%' AND name NOT LIKE 'sqlite_%'";
    let mut names = reader.prepare(names).unwrap();
    let names = names.query_map([], |row| row.get::<_, String>(0)).unwrap();
    let of = |name: &str| {
        let mut query = reader.prepare(&format!("SELECT * FROM {name}")).unwrap();
        let count = query.column_count();
        let rows = query.query_map([], |row| {
            let columns: Vec<ValueRef<'_>> = (0..count)
                .map(|at| row.get_ref(at))
                .collect::<Result<_, _>>()?;
            Ok(format!("{columns:?}"))
        });
        rows.unwrap().map(Result::unwrap).collect()
    };
    let tables = names.map(Result::unwrap);
    tables.map(|name| (name.clone(), of(&name))).collect()
}

/// An operator has turned the fan on. The revision that is rolled back has given the point another name, or has brought the
/// point. The fan stays on, the claim stays as it is, and nobody asks the device for anything.
#[tokio::test]
async fn an_operator_claim_stays_in_place_when_the_site_configuration_is_rolled_back() {
    let renames = [json!([point(1, "Fan")]), json!([point(1, "Blower")])];
    let brings = [json!([point(2, "Pump")]), json!([point(1, "Fan")])];
    for revisions in [renames, brings] {
        let (mut node, fan) = (Node::after(&revisions), Fan::default());
        let path = commands(&node.site, &fan);
        let request = WriteRequest {
            key: RequestKey::new("on").unwrap(),
            writer: Asks::PersonAsNamed(PersonName::new("Ada").unwrap()),
            point: id(1),
            level: Level::Operator,
            value: sample::Value::Boolean(true),
            unit: None,
            reason: FieldText::new("the room is too warm"),
            end: AskedEnd::Default,
        };
        let answer = path.write(request).await;
        assert_eq!(answer.outcome, Outcome::Applied);
        let claim = answer.claim.unwrap();
        let (before, asked) = (all_else(&node.site), fan.asked.load(Ordering::SeqCst));
        assert_eq!(before["points_claim"].len(), 1);

        assert_eq!(node.is_rolled_back(2, 2), []);
        assert_eq!(all_else(&node.site), before);
        let now = path.claim(claim.id).await.unwrap().unwrap();
        assert_eq!((now.state, now), (ClaimState::Applied, claim));
        assert_eq!(*fan.slot.lock().unwrap(), Some(Held::Boolean(true)));
        assert_eq!(fan.asked.load(Ordering::SeqCst), asked);
    }
}
