//! The parts of the node that act on their own, and the id that this site has for each.

use rusqlite::types::Type;
use rusqlite::{Error, OptionalExtension, Transaction};

use crate::id::ServiceId;
use crate::store::{Shape, StoreError};

/// The table of the node services: an entity table with one row for each. Nothing in it is configured, so no site
/// revision has it.
pub const SHAPE: Shape = Shape {
    name: "base_service",
    table: "\
CREATE TABLE base_service (
    id TEXT NOT NULL,
    code TEXT NOT NULL
) STRICT",
    indexes: &[
        (
            "base_service_by_code",
            "CREATE UNIQUE INDEX base_service_by_code ON base_service (code)",
        ),
        (
            "base_service_by_id",
            "CREATE UNIQUE INDEX base_service_by_id ON base_service (id)",
        ),
    ],
};

/// A part of the node that acts when nobody asked for it. This is the one list of them: whoever builds another one
/// adds it here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeService {
    /// The process of the node: it starts and it stops.
    Node,
    /// The part that stores the fault events, by the code that it has as a part.
    EventRecorder,
    /// The node's settings file, as the author of what it says of the site.
    NodeFile,
    /// The part that tells of the health of the networks and the devices, by the code that it has as a part.
    HealthEvents,
}

impl NodeService {
    /// Every service. The start of the node gives each of them its id.
    pub const ALL: [Self; 4] = [
        Self::Node,
        Self::EventRecorder,
        Self::NodeFile,
        Self::HealthEvents,
    ];

    /// Its one spelling in the store.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::EventRecorder => "event_recorder",
            Self::NodeFile => "node_file",
            Self::HealthEvents => "health_events",
        }
    }

    /// What it is called where a person reads who acted. An entry keeps it, and says by it which service it was. So it
    /// stays for good, as the code does.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Node => "Node",
            Self::EventRecorder => "Event recorder",
            Self::NodeFile => "Node file",
            Self::HealthEvents => "Health events",
        }
    }

    /// The service with this [name](Self::name).
    pub(super) fn called(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|service| service.name() == name)
    }

    /// The id that this site has for the service, read inside `change`. When it has none yet, `fresh` is it from now
    /// on, and never another one. `fresh` was minted for this call.
    ///
    /// The writer of the change has the table of [`SHAPE`]. Keep the id once the change is
    /// [stored](crate::store::Writer::change), and not before.
    ///
    /// # Errors
    ///
    /// [`StoreError`], also when the id in the store is none. The change is to be given up then.
    pub fn id(self, change: &Transaction<'_>, fresh: ServiceId) -> Result<ServiceId, StoreError> {
        let find = "SELECT id FROM base_service WHERE code = ?";
        let found = change.query_row(find, [self.code()], |row| {
            let id = row.get_ref(0)?.as_str()?.parse::<ServiceId>();
            id.map_err(|error| Error::FromSqlConversionFailure(0, Type::Text, error.into()))
        });
        let why = |error| SHAPE.why(change, error);
        if let Some(id) = found.optional().map_err(why)? {
            return Ok(id);
        }
        let make = "INSERT INTO base_service (id, code) VALUES (?, ?)";
        let made = change.execute(make, [&fresh.to_string(), self.code()]);
        made.map_err(why)?;
        Ok(fresh)
    }
}
