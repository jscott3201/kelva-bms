//! What the parts of the node run by: the site, as one value.
//!
//! A start makes [`RunsBy`] once, before its first part, and builds every part from it. So no part can run by another site
//! than the others.
//!
//! The node file still says what the site is. Once a start publishes that (AIO-1029), the head revision says it, and
//! this is the one place that changes for it.
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md` (AIO-17), "How a running node
//! takes a change".

use std::sync::Arc;

use kelva_base::id::EquipmentId;
use kelva_base::time_zone::TimeZone;
use kelva_drivers::bacnet::{IpPort, NetworkSettings};
use kelva_model::rows::SiteRows;
use kelva_runtime::author::Author;
use kelva_runtime::record::binding::ChosenInput;
use kelva_runtime::rule::FaultRule;

use crate::configuration::{Configuration, ConfiguredPoint, NoRow, Site, rows_of};

/// The site that the parts of this start run by. Nothing in it changes.
#[derive(Debug)]
pub(super) struct RunsBy {
    site: Site,
    zone: TimeZone,
    rows: SiteRows,
    inputs: Vec<ChosenInput>,
}

impl RunsBy {
    /// The site of the node file. There is no other way to make one.
    ///
    /// # Errors
    ///
    /// [`NoRow`] when something of the site has no row. A fault rule goes on after a stop only when the rows say that its
    /// points are bound to the same things, so without them it would start fresh each time. No file that was checked comes
    /// to this.
    pub(super) fn of_the_file(configuration: &Configuration) -> Result<Self, NoRow> {
        let site = configuration.site().clone();
        let rows = rows_of(&site)?;
        // Whoever wrote the file chose the point of each input.
        let chosen_by = Author::NodeFile(configuration.file());
        let inputs = site.inputs().iter().map(|binding| ChosenInput {
            binding: binding.clone(),
            chosen_by: chosen_by.clone(),
        });
        Ok(Self {
            inputs: inputs.collect(),
            zone: configuration.zone_of_the_check().clone(),
            site,
            rows,
        })
    }

    /// The time zone of the site, with the zone data that every other zone comes from too. Whoever needs either asks here,
    /// and nobody reads the key of the node file.
    ///
    /// It is the zone of the node file, and UTC when that names none. It is never that of the operating system.
    pub(super) const fn zone(&self) -> &TimeZone {
        &self.zone
    }

    /// The UDP port of the node on the BACnet/IP network.
    pub(super) const fn port(&self) -> IpPort {
        self.site.port()
    }

    /// The network and its one device, with the limits of the driver.
    pub(super) const fn network(&self) -> &NetworkSettings {
        self.site.network()
    }

    /// The points, each of which is collected, in the order in which the [`Site`] has them.
    pub(super) fn points(&self) -> &[ConfiguredPoint] {
        self.site.points()
    }

    /// The fault rule.
    pub(super) const fn rule(&self) -> &Arc<FaultRule> {
        self.site.rule()
    }

    /// The piece of equipment that the rule watches.
    pub(super) const fn equipment(&self) -> EquipmentId {
        self.site.equipment()
    }

    /// What feeds each input of the rule, and who chose that, in the order in which the [`Site`] has them.
    pub(super) fn inputs(&self) -> &[ChosenInput] {
        &self.inputs
    }

    /// The rows that say the site.
    pub(super) const fn rows(&self) -> &SiteRows {
        &self.rows
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use kelva_base::digest::Digest;
    use kelva_base::id::PointId;

    use super::*;
    use crate::node::tests::building::{Building, fan, id, setpoint, status};

    /// In the order of rows, which is that of the ids and of the names of the inputs, both would be another one here.
    #[tokio::test(start_paused = true)]
    async fn the_site_of_a_file_is_run_in_the_order_of_the_file_and_the_file_has_chosen_each_input()
    {
        let mut building = Building::new().await;
        let last: PointId = id(0);
        let in_place_of_the_setpoint = |before: &str, after: &str| {
            let text = |point| format!("{before}\"{point}\"{after}");
            (text(setpoint()), text(last))
        };
        building.edits = vec![
            in_place_of_the_setpoint("id = ", "\nname"),
            in_place_of_the_setpoint(", ", "]"),
        ];
        let configuration = building.configuration();
        let site = configuration.site();
        let runs_by = RunsBy::of_the_file(&configuration).unwrap();

        assert_eq!(runs_by.points(), site.points());
        let points: Vec<_> = { runs_by.points().iter() }.map(|it| it.point.id).collect();
        assert_eq!(points, [fan(), status(), last]);
        assert!(last < fan());

        let file = Author::NodeFile(Digest::of(building.file().as_bytes()));
        let input = |at: usize, name: &str| {
            let it = &runs_by.inputs()[at];
            assert_eq!((&*it.binding.input, &it.chosen_by), (name, &file));
            assert_eq!(it.binding, site.inputs()[at]);
        };
        assert_eq!(runs_by.inputs().len(), 2);
        input(0, "Start_Stop_Command__Supply_Fan");
        input(1, "Fan_On_Off_Status__Supply_Fan");
        assert_eq!(*runs_by.rows(), rows_of(site).unwrap());
    }
}
