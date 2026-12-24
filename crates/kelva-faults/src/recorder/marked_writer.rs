//! The writer of a recorder, which nobody can use without the mark that its thread is at the store.

use kelva_base::store::{ServiceWriter, Trips};
use kelva_base::supervision::Place;

/// The writer and the mark. Both are private here, so a call to the store that leaves out the mark does not build.
#[derive(Debug)]
pub(super) struct MarkedWriter {
    writer: ServiceWriter,
    place: Place,
}

impl MarkedWriter {
    pub(super) fn of(writer: ServiceWriter) -> Self {
        Self {
            writer,
            place: Place::default(),
        }
    }

    /// Makes a call to the store. Whoever watches the thread sees that it is there.
    pub(super) fn at_the_store<T>(&mut self, call: impl FnOnce(&mut ServiceWriter) -> T) -> T {
        self.place.at_the_store(|| call(&mut self.writer))
    }

    /// Has the next call go to the store also when the writer would still leave it alone. This one does not go there.
    pub(super) fn pass_over_the_pause(&mut self) {
        self.writer.pass_over_the_pause();
    }

    /// Counts what holds the store for too long. It waits for nothing.
    pub(super) fn trips(&self) -> Trips {
        self.writer.trips()
    }

    /// The mark, for whoever watches the thread.
    pub(super) fn place(&self) -> Place {
        self.place.clone()
    }
}
