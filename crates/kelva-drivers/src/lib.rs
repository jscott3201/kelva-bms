//! The driver contract and the compiled-in field protocol drivers (BACnet first).
//!
//! - [`contract`]: what every driver offers and how it says what it found. A driver is started once
//!   and gives three separate values: the read half, the write half and the diagnose half.
//! - [`bacnet`]: the BACnet driver. It reads one device over one network, by polling.
//!
//! A driver never decides what a value means. It hands on what the device said, when the answer
//! arrived and what went wrong; `kelva-points` judges it. So this crate knows nothing of the point
//! table, and no type here is one of the table's.
//!
//! The design is the driver binding note, `docs/design/driver-binding.md` (AIO-8), and the common
//! driver model, `docs/design/driver-model.md`. Nothing here is a stable surface before 1.0.

pub mod bacnet;
pub mod contract;
