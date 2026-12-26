//! How often the node has started, as one of the [answers](super::Answer) of the registry.

/// How many starts of the node lie in the hour that ends with this start, whatever each of them was for.
///
/// The hour ends with the start and not with the moment of the look, so the number is the same for as long as the node runs.
/// It is worked out by the boot clock alone. That one says nothing of the time between the end of a run and the next boot of
/// the box, which then counts as none. So a start of long ago can be among them, and none of the hour is missing that the
/// journal shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Starts {
    /// How many there are, this one included.
    pub within_an_hour: u32,
    /// Whether nobody has looked for more: there were very many already, or the journal could not be read any further.
    pub is_at_least: bool,
    /// How many times the box was started between the oldest of them and this one, without the boots of which the journal shows
    /// no start. At 0 each of them is known to be of that hour, but for one whose entry in the journal is damaged or lost.
    pub across_reboots: u32,
    /// Whether they are so many that somebody should look why. It is over when this run is an hour old.
    pub is_flagged: bool,
}
