//! Scripted stories that drive the device through a fault and out of it.
//!
//! A scenario only moves the device. Whoever plays it reads the points and judges them.

use std::time::Duration;

use tokio::time::{Instant, sleep_until};

use crate::device::{DeviceError, SimulatedDevice};
use crate::point::{ACTIVE, Point};

/// When [`supply_fan_fails_to_start`] commands the fan on, from the start of the scenario.
pub const FAN_COMMANDED_AT: Duration = Duration::from_secs(8);

/// When [`supply_fan_fails_to_start`] lets the fan prove.
pub const FAN_PROVES_AT: Duration = Duration::from_secs(33);

/// When [`supply_fan_fails_to_start`] ends.
pub const END: Duration = Duration::from_secs(50);

/// The priority that the scenario commands the fan at: where a write with no priority lands, such
/// as the controller's own schedule. It leaves the slots that the node writes free.
pub const FAN_COMMAND_PRIORITY: u8 = 16;

/// The supply fan is commanded on at [`FAN_COMMANDED_AT`], and its status is held off until
/// [`FAN_PROVES_AT`], so the fan does not prove for the time between the two. Then its status
/// follows the command again and the fan proves. The scenario ends at [`END`] with the fan running.
/// Start it with the fan off.
///
/// # Errors
///
/// The first [`DeviceError`] of an action, which ends the scenario there.
pub async fn supply_fan_fails_to_start(device: &SimulatedDevice) -> Result<(), DeviceError> {
    let start = Instant::now();
    device.hold_fan_status_off().await?;

    sleep_until(start + FAN_COMMANDED_AT).await;
    device
        .write_slot(Point::SupplyFanCommand, FAN_COMMAND_PRIORITY, ACTIVE)
        .await?;

    sleep_until(start + FAN_PROVES_AT).await;
    device.release_fan_status().await?;

    sleep_until(start + END).await;
    Ok(())
}
