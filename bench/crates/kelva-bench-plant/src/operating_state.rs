//! The operating state of the air handler, from 1 to 5.

use crate::Openings;

/// The operating state after Guideline 36 (5.16.14), from the commands and the status as they are served:
///
/// | State | Heating valve | Cooling valve | Outdoor air damper |
/// | --- | --- | --- | --- |
/// | 1 | above 0 | 0 | at its least opening |
/// | 2 | 0 | 0 | above its least opening, up to fully open |
/// | 3 | 0 | above 0 | fully open |
/// | 4 | 0 | above 0 | at its least opening |
/// | 5 | everything else, and with a fan that is not commanded on or not proven | | |
///
/// `proven` is whether the fan is commanded on and reads as running, and `least` the least opening that holds in the
/// step. With a least opening of 1 the damper is at it and fully open at once: that is 4.
pub(crate) fn operating_state(proven: bool, commands: &Openings, least: f64) -> u8 {
    let damper = commands.outdoor_damper;
    match (commands.heating_valve > 0.0, commands.cooling_valve > 0.0) {
        _ if !proven => 5,
        (true, false) if damper == least => 1,
        (false, false) if damper > least => 2,
        (false, true) if damper == least => 4,
        (false, true) if damper == 1.0 => 3,
        _ => 5,
    }
}
