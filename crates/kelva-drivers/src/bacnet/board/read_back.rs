//! What a write read back, for the streams of the points at its slot.
//!
//! A write reads the slot again when it is done, and the driver hands what that read found to the points at
//! the slot as an ordinary sample. So the point shows the new value without waiting for the next regular
//! read. A release hands nothing on: its value comes with the next regular read.
//!
//! It is a read beside the regular ones, and it ends nothing that the board knows of the device: no loss,
//! no replacement, no down mark and no count of misses. Only a regular read ends a loss or a replacement,
//! and only a regular read begins the values of a collection. Another device that its flags read finds is
//! news, as from any call. And a down mark of the device that comes later is not dated before the sample
//! that was handed on.
//!
//! So a point takes it only while nothing speaks against it: the driver runs and the device is neither lost
//! nor replaced, nothing newer is known of the device than the place where that read began, and the point
//! has been read since its collection began or since it last went down. A sample for a point that is down
//! would end its down mark for the reader, while the board still holds it and would not tell it again.

use kelva_base::id::PointId;

use super::Board;
use super::state::{Place, State};
use crate::bacnet::values::ObjectAddress;
use crate::contract::{Sample, Update, UpdateSink};

impl Board {
    /// Whether a value that was read back at `address`, by a read that began at `began`, would go to any
    /// stream now. It is only a question: [`read_back`](Self::read_back) asks it again.
    pub(in crate::bacnet) fn wants_read_back(&self, began: Place, address: ObjectAddress) -> bool {
        self.running()
            .is_some_and(|state| state.takers(began, address).next().is_some())
    }

    /// Hands a value that a write read back at `address` to each point there that may take it,
    /// as `sample` makes it for the point. `began` is the place where the read began. Gives how many streams
    /// took it.
    ///
    /// It never waits: a stream holds one sample of a point and a newer one takes its place. A stream
    /// without a reader takes nothing.
    ///
    /// No down mark of the device is dated before a sample that a stream took: what is found out while it
    /// was read back is told later, and would look outdated beside the sample.
    pub(in crate::bacnet) fn read_back(
        &self,
        began: Place,
        address: ObjectAddress,
        sample: impl Fn(PointId) -> Sample,
    ) -> usize {
        let Some(mut state) = self.running() else {
            return 0;
        };
        let mut handed_on = Vec::new();
        for (point, sink) in state.takers(began, address) {
            let sample = sample(point);
            let arrived = sample.arrived;
            if sink.send(Update::Sample(sample)) {
                handed_on.push(arrived);
            }
        }
        for arrived in &handed_on {
            state.device.hands_on(*arrived);
        }
        handed_on.len()
    }
}

impl State {
    /// The points that take a value read back at `address`, by a read that began at `began`, with their
    /// streams.
    fn takers(
        &self,
        began: Place,
        address: ObjectAddress,
    ) -> impl Iterator<Item = (PointId, &UpdateSink)> {
        let counts = self.is_there().is_ok() && self.device.newest < began;
        let points = self.points.iter().filter(move |_| counts);
        let live = points.filter(move |(_, watched)| {
            watched.address == address && watched.is_read && watched.down.is_none()
        });
        live.filter_map(|(point, watched)| {
            let stream = self.streams.get(&watched.stream)?;
            let sink = &stream.sink;
            sink.has_reader().then_some((*point, sink))
        })
    }
}
