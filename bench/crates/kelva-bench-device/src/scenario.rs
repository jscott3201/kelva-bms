//! Scripted stories that drive the device through a fault and out of it.
//!
//! A scenario only moves the device. Whoever plays it reads the points and judges them.

use std::time::Duration;

use tokio::time::{Instant, sleep_until};

use crate::device::{DeviceError, SimulatedDevice};
use crate::point::{ACTIVE, Point};

/// How long the fan must be commanded on without proving before the library's rule for supply fan
/// proof of operation (AHU-0039) reports that it failed to start.
pub const START_PROOF_TIME: Duration = Duration::from_secs(15);

/// When [`supply_fan_fails_to_start`] commands the fan on, from the start of the scenario.
pub const FAN_COMMANDED_AT: Duration = Duration::from_secs(8);

/// When [`supply_fan_fails_to_start`] lets the fan prove.
pub const FAN_PROVES_AT: Duration = Duration::from_secs(33);

/// When [`supply_fan_fails_to_start`] ends.
pub const END: Duration = Duration::from_secs(50);

/// The priority that the scenario commands the fan at: where a write with no priority lands, such
/// as the controller's own schedule. It leaves the slots that the node writes free.
pub const FAN_COMMAND_PRIORITY: u8 = 16;

/// The supply fan is commanded on and does not prove for 25 s. Then it proves and keeps running.
///
/// That is longer than [`START_PROOF_TIME`], so AHU-0039 trips, and it clears when the status
/// arrives. The steps fall between the 5 s steps that the rule is verified at, never on one, so a
/// reader at that period sees each step whole. Start it with the fan off.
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
