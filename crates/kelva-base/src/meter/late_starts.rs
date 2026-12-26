//! How late the frames of a scan thread start, as one of the [answers](super::Answer) of the registry.

use std::fmt;

/// How late the frames of one scan thread have started since the node began, as a share of the period of each.
///
/// A frame that never started is not among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LateStarts {
    /// The name of the thread.
    pub thread: String,
    /// Upper bounds of the share in per cent, from the lowest on, and how many frames started within each of them and over the
    /// one before.
    pub within: Vec<(u32, u64)>,
    /// How many started later than the last bound.
    pub later: u64,
}

/// Such as `3599 up to 1 %, 1 up to 5 %, 0 later`.
impl fmt::Display for LateStarts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (bound, frames) in &self.within {
            write!(f, "{frames} up to {bound} %, ")?;
        }
        write!(f, "{} later", self.later)
    }
}
