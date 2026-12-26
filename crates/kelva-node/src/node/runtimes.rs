//! The two runtimes of a node: one for its core and one for its services.
//!
//! Nothing that a person, an agent or a service does may hold up the lease of a claim, the answer of a device or a release. So
//! a service that blocks its worker, or is flooded, has to be on another runtime than the parts that do those.
//!
//! | Runtime | What runs there |
//! | --- | --- |
//! | Core | The driver, the collection, command authority, and the node's own task with the start, the stop and the log of the health |
//! | Services | The API with its connections, its streams and its questions to the store |
//!
//! # Handed over, and never picked up
//!
//! What a task spawns lands where the task runs. The node's own task runs on the core runtime, so what it spawns, waits for
//! by a timer or has done where it may block is there without a word. Whatever belongs to a service has to name the
//! [service runtime](ServiceRuntime), which whoever starts the node hands over. The two are types of their own, and a
//! [`Task`](super::parts::Task) has the one that it runs on in its type. So the API does not compile on the core runtime, and
//! command authority does not on that of the services.
//!
//! They may be the same one, as in a test that has a single thread. Everything holds then but that one is apart from the other.
//! The binary makes two.
//!
//! The design is the supervision note, `docs/design/supervision-recovery.md` (AIO-537), "Bulkheads".

use tokio::runtime::{EnterGuard, Handle};
use tokio::task::JoinHandle;

/// The runtime of the core parts and of the node's own task.
#[derive(Clone, Debug)]
pub(super) struct CoreRuntime(Handle);

impl CoreRuntime {
    /// The one that the caller runs on. It is for the node's own task, which is what makes a runtime the core one.
    pub(super) fn of_this_task() -> Self {
        Self(Handle::current())
    }
}

/// The runtime of the services that are tasks.
#[derive(Clone, Debug)]
pub struct ServiceRuntime(Handle);

impl ServiceRuntime {
    /// This one. It goes on for as long as the node runs, with time and I/O enabled.
    #[must_use]
    pub const fn of(runtime: Handle) -> Self {
        Self(runtime)
    }

    /// Has whatever this thread does next belong here, until what this gives is dropped: a socket is with the runtime that
    /// its handle is made on.
    pub(super) fn enter(&self) -> EnterGuard<'_> {
        self.0.enter()
    }

    /// Does `work` on a thread of it that may block.
    pub(super) fn spawn_blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> JoinHandle<T> {
        self.0.spawn_blocking(work)
    }
}

/// One of the two.
pub(super) trait OneOfTheTwo {
    fn handle(&self) -> &Handle;
}

impl OneOfTheTwo for CoreRuntime {
    fn handle(&self) -> &Handle {
        &self.0
    }
}

impl OneOfTheTwo for ServiceRuntime {
    fn handle(&self) -> &Handle {
        &self.0
    }
}
