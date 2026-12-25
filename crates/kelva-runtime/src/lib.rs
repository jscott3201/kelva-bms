//! The control runtime: hosts engine instances for fault rules and sequences.
//!
//! Today it runs one fault rule of the library on one piece of equipment:
//!
//! 1. [`rule`]: a rule as the library ships it, loaded and checked once.
//! 2. [`binding`]: which point feeds which input of the rule, and what each input demands of it. [`author`] is who
//!    decided something of that.
//! 3. [`instance`]: the rule running. It decides which frame is due, checks the inputs at the gate
//!    and runs the program. It takes the time from its caller, and waits for no device and no disk.
//! 4. [`offset`]: where in its period an instance runs, so that those of one period are spread over it.
//! 5. [`continuity`]: whether a frame follows the one before it, which the engine's own trackers say.
//!    When it does not, the program starts fresh.
//! 6. [`losses`]: where a loss is told that no frame can see, such as a step of the clock.
//! 7. [`gap`]: how long an instance was away when the node had stopped, or that nobody can tell.
//! 8. [`scan`]: the few threads that wait for the frames and run them. Each instance has its place on one.
//! 9. [`loader`]: the thread that makes the first engine of an instance, and the one after a panic.
//! 10. [`frame`] and [`sink`]: what a frame gives, and the bounded way out.
//! 11. [`journal`]: what the node writes into its journal of all this.
//! 12. [`record`]: the programs and the bindings in the node store, whose revisions never change. Its tables are of the record kinds
//!     entity, content revision and append-only log.
//! 13. [`snapshot`]: the state of a fault rule from its last frame, for the next start of the node. Its table is of the record
//!     kind runtime.
//! 14. [`state_writer`]: the thread that stores the snapshots at an orderly stop.
//! 15. [`restart`]: whether a rule goes on from its snapshot when the node is back. An instance that is started with one asks
//!     that. The node starts none like that yet, so every rule starts fresh.
//!
//! The runtime reads values from the latest-value table and never calls a driver. It writes to no
//! equipment: a fault rule has no way to.
//!
//! Shadow and active sequences and shedding are not here yet.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md` (AIO-7), and for the answers
//! the fault detection note, `docs/design/fault-detection.md` (AIO-16). Nothing here is a stable
//! surface before 1.0.

pub mod author;
pub mod binding;
mod boundary;
pub mod continuity;
pub mod frame;
pub mod gap;
mod gate;
pub mod instance;
pub mod journal;
pub mod loader;
pub mod losses;
pub mod offset;
pub mod period;
pub mod record;
pub mod restart;
mod row;
pub mod rule;
pub mod scan;
pub mod sink;
pub mod snapshot;
pub mod state_writer;

#[cfg(test)]
mod tests;
