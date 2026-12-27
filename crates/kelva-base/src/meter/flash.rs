//! How worn the flash is that holds the data of the node, as one of the [answers](super::Answer) of the registry.

use std::fmt;
use std::time::Duration;

use super::Reason;

/// What is known of the device that holds the data of the node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flash {
    /// The whole device, not a partition of it, by the name that the operating system has for it, such as `mmcblk0`. `None`
    /// when nobody can tell which one it is.
    pub device: Option<String>,
    /// How worn it is, or why nobody can say now.
    pub wear: Result<Wear, Reason>,
    /// Whether a look of this run has found it [near its end](Wear::is_near_its_end), so that somebody should replace it. No
    /// flash gets better. So it stays up until the node ends, also when a later look can read nothing or hangs.
    pub is_flagged: bool,
}

/// What an eMMC has said of itself **when the box was started**. It is no newer than that, however late somebody asks.
///
/// Each figure can be unknown by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wear {
    /// How long ago that was, by the boot clock.
    pub since_boot: Duration,
    /// The device's own estimate for its memory of type A.
    pub life_a: Result<LifeUsed, Reason>,
    /// The same for type B.
    pub life_b: Result<LifeUsed, Reason>,
    /// How many of its spare blocks are left.
    pub pre_end_of_life: Result<PreEndOfLife, Reason>,
}

impl Wear {
    /// Whether most of the spare blocks are used, or all of the life that the device estimates for one of its two types. One
    /// figure is enough, whatever the others say.
    #[must_use]
    pub fn is_near_its_end(&self) -> bool {
        let is_used_up = [self.life_a, self.life_b].contains(&Ok(LifeUsed::All));
        let spare = self.pre_end_of_life;
        is_used_up || matches!(spare, Ok(PreEndOfLife::Warning | PreEndOfLife::Urgent))
    }
}

/// How much of its estimated life a device has used. It says that in steps of ten per cent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifeUsed {
    /// Its present step, which ends at so many per cent.
    UpTo(u8),
    /// All of it. The device can go on for a while.
    All,
}

/// Such as `up to 20 %`, or `all`.
impl fmt::Display for LifeUsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UpTo(per_cent) => write!(f, "up to {per_cent} %"),
            Self::All => f.write_str("all"),
        }
    }
}

/// What a device says of the blocks that it has in reserve for worn ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreEndOfLife {
    /// There are enough.
    Normal,
    /// It has used 80 per cent of them.
    Warning,
    /// Hardly any are left.
    Urgent,
}

/// Its one spelling.
impl fmt::Display for PreEndOfLife {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Normal => "normal",
            Self::Warning => "warning",
            Self::Urgent => "urgent",
        })
    }
}

#[cfg(test)]
mod tests;
