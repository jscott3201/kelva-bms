//! The memory of the whole process, and what of it the parts do not explain.
//!
//! # Where the total comes from
//!
//! It is `VmRSS` in `/proc/self/status`, the resident memory as Linux knows it, which is what the budget is about. The same
//! number stands in `/proc/self/statm`, but in pages, whose size differs from one board to another and cannot be asked for
//! without `unsafe` or another crate. The kernel adds it up now and then for each thread, so its manual calls it inaccurate
//! (`proc_pid_status(5)` and `proc_pid_statm(5)`), and it is [estimated](Found::Estimated) here. The exact one, in
//! `smaps_rollup`, costs a walk over all of the memory. What was swapped out is in neither. The parts still say it, so on a
//! machine that swaps they can [say more](Reason::PartsSayMore) than the total with estimates that are right.
//!
//! # What is left out of the sum
//!
//! A part that says [at most](Found::AtMost) so much is not in the sum. Its number is that of a full part, and can be larger
//! than the whole process while the part holds nearly nothing. So whatever it really takes is
//! [not accounted for](Memory::not_accounted), beside the program itself, the stacks of the threads and what the allocator
//! keeps for later.

use std::fs;

use super::{Found, PartReading, Reading, Reason, Said};

/// The memory of the process at one look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    /// How many bytes of it are resident, as the operating system says.
    pub total: Reading,
    /// How many of these are left without the parts that estimate theirs.
    ///
    /// It is unknown when the total is, when a part has not answered, because that part would pass for nobody's, and when
    /// the parts say more than the total.
    pub not_accounted: Reading,
}

impl Memory {
    /// Reads the total now, which is right after `parts` have answered.
    pub(super) fn beside(parts: &[PartReading]) -> Self {
        let total = resident();
        let not_accounted = left_of(total, parts);
        Self {
            total,
            not_accounted,
        }
    }
}

fn resident() -> Reading {
    if !cfg!(target_os = "linux") {
        return Reading::Unknown(Reason::NotOnThisSystem);
    }
    // One that cannot be read says as much as an empty one.
    let status = fs::read_to_string("/proc/self/status");
    resident_in(&status.unwrap_or_default())
}

/// The resident memory in the `status` of a process, where its line is such as `VmRSS: 13484 kB`.
fn resident_in(status: &str) -> Reading {
    let mut lines = status.lines();
    let number = lines.find_map(|line| line.strip_prefix("VmRSS:")?.strip_suffix("kB"));
    let number = number.and_then(|number| number.trim().parse().ok());
    let bytes = number.and_then(|number: u64| number.checked_mul(1024));
    // A process that reads this takes some.
    let bytes = bytes.filter(|bytes| *bytes > 0);
    bytes.map_or(Reading::Unknown(Reason::NotRead), |bytes| {
        Reading::Known(bytes, Found::Estimated)
    })
}

fn left_of(total: Reading, parts: &[PartReading]) -> Reading {
    let Reading::Known(bytes, _) = total else {
        return total;
    };
    let mut together = 0_u64;
    for part in parts {
        match part.said {
            Said::Memory(unknown @ Reading::Unknown(_)) => return unknown,
            Said::Memory(Reading::Known(bytes, Found::Estimated)) => {
                together = together.saturating_add(bytes);
            }
            Said::Memory(Reading::Known(_, Found::AtMost | Found::Counted))
            | Said::Written { .. }
            | Said::Answered(_) => {}
        }
    }
    let left = bytes.checked_sub(together);
    left.map_or(Reading::Unknown(Reason::PartsSayMore), |left| {
        Reading::Known(left, Found::Estimated)
    })
}

#[cfg(test)]
mod tests;
