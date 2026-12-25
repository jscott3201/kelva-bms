//! How much of the site configuration one plan or publish has in memory, worked out from the stored text.
//!
//! The length of a text is no bound for the memory that it takes once it is read, and neither is the number of its
//! values: an object of one member, `{"a":1}`, takes some 650 bytes, and a number in a list 32 to 64. So what is counted
//! here is what each value takes. That needs no more than one look at each byte of the text, and nothing is built for it.

use serde_json::Value;

use crate::canonical::MAX_DEPTH;
use crate::draft::{LARGEST_CALL, MOST_IN_A_CALL};
use crate::rows::{Fields, RowId};

/// The most bytes that a plan or a publish loads: the head and the changes of the draft together, and for a publish on a
/// head that moved also the sections of the older head that the draft touches, where they are other ones.
///
/// It keeps the whole process inside of the 250 MB that a node has for one plan or publish. Measured in release builds, each
/// in a process of its own that plans once and then publishes, as the most resident memory of ten runs and rounded up to
/// 5 MB. A process that does nothing has 6 MB.
///
/// | What is planned and published | MB |
/// | --- | --- |
/// | 60,000 changes with 25,000 new points and what they mean, on a site without a revision | 135 |
/// | 24,000 edited points on a head with 27,000 points and what they mean | 155 |
/// | The same on a head that has moved | 165 |
/// | The heaviest new rows, as many as there can be | 170 |
/// | The heaviest two heads that a publish compares | 200 |
/// | The heaviest head with the most edits beside it | 230 |
/// | The heaviest edited rows, as many as there can be | 240 |
/// | Edited rows with the longest keys, on a head that moves while the subsystems are asked | 250 |
///
/// The last one is the closest to the limit: 247.5 MB at most in 72 runs.
///
/// Rows that are not right can be heavier for their length, and nothing is published of them:
///
/// | What is planned, with findings | MB |
/// | --- | --- |
/// | The most changes, each with as many small values as fit | 210 |
/// | New rows of lists that have just grown | 210 |
/// | The heaviest head with the heaviest changes beside it | 225 |
/// | The heaviest edited rows, which are in memory three times | 225 |
/// | The heaviest new rows on a site without a revision | 230 |
/// | New rows with the longest keys | 235 |
///
/// This is on macOS. There the process grows by 14 to 19 MB with each further plan and publish: the allocator keeps large
/// blocks that are free, to use them again, and nothing of an older plan is left. On Linux with glibc, in a container, what
/// can be published takes 107 to 196 MB, and what has findings at most 212. A process that plans 30 times stays at 118 to
/// 124 MB there.
pub const HEAVIEST_LOAD: usize = 210_000_000;

/// The most bytes that a head takes, counted in the same way. It leaves room for one full call of changes, so a site that
/// is as large as it may be can still be changed.
///
/// A head can be past it only when a node with another limit has published it. It still takes changes that do not make it
/// larger, while it and they are inside of [`HEAVIEST_LOAD`]. Past that one it has no plan.
pub const HEAVIEST_HEAD: usize = HEAVIEST_LOAD - HEAVIEST_CALL;

/// What the changes of one call take at most. The shortest text for an object in another one has five bytes, `{"":`
/// and `}`, and no value takes more for its length.
pub const HEAVIEST_CALL: usize = LARGEST_CALL / 5 * (allocated(NODE) + 5) + MOST_IN_A_CALL * ROW;

/// What a row of a draft takes beside its fields and its key: the name of its record, and its places in the lists that a
/// plan makes.
const ROW: usize = 512;

/// How often the key of a row is there at a time: with what was drafted, in the site, and in the plan.
const KEYS: usize = 3;

/// What a row of a draft with this key takes beside its fields. A call counts the bytes of its keys as well, so
/// [`HEAVIEST_CALL`] has room for them.
pub(crate) const fn beside_the_fields(key: &str) -> usize {
    ROW + KEYS * allocated(key.len())
}

/// What a row takes more in [`SiteRows`](crate::rows::SiteRows) than in its section: the name of its record, which stands
/// there once for all of its rows, and a wider place. A node of a map that has just been split is half empty, so the place
/// counts twice.
pub(crate) const fn by_itself(record: &str) -> usize {
    let wider = size_of::<(RowId, Fields)>() - size_of::<(String, Value)>();
    allocated(record.len()) + 2 * wider
}

/// The bytes of a value in a list.
const SLOT: usize = size_of::<Value>();

/// The most members that one node of an object holds, and how many it still has when it was split.
const IN_A_NODE: usize = 11;
const AFTER_A_SPLIT: usize = 6;

/// The bytes of a node: the keys, the values, and how the node hangs together with the others.
const NODE: usize = IN_A_NODE * (size_of::<String>() + SLOT) + 16;

/// The bytes that a node has more when it leads to others.
const LEADS_ON: usize = (IN_A_NODE + 1) * size_of::<usize>();

/// How many bytes the JSON `text` takes in memory, as the text itself and once more when it is read.
///
/// It comes a little above what the text really takes. A text that somebody has altered so that it is no JSON is not
/// noticed here, and nothing is built of what comes behind the place where a reader would stop.
pub(crate) fn weight(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut weight = allocated(bytes.len());
    // The lists and objects around the place: whether it is an object, and how many members or items it has.
    let mut around: Vec<(bool, usize)> = Vec::new();
    let mut at = 0;
    while let Some(byte) = bytes.get(at) {
        at += 1;
        match byte {
            b'"' => {
                let start = at;
                while let Some(byte) = bytes.get(at).filter(|byte| **byte != b'"') {
                    at += if *byte == b'\\' { 2 } else { 1 };
                }
                weight += allocated(at - start);
                at += 1;
            }
            b'{' | b'[' => {
                if around.len() == MAX_DEPTH {
                    // No reader goes on here.
                    return weight;
                }
                let is_empty = matches!(bytes.get(at), Some(b'}' | b']'));
                let is_object = *byte == b'{';
                around.push((is_object, usize::from(!is_empty)));
                if !is_empty {
                    weight += place_of(is_object, 1);
                }
            }
            b'}' | b']' => drop(around.pop()),
            b',' => {
                if let Some((is_object, count)) = around.last_mut() {
                    *count += 1;
                    weight += place_of(*is_object, *count);
                }
            }
            _ => {}
        }
    }
    weight
}

/// What comes to an object or a list with the member or item of this number, which counts from 1.
const fn place_of(is_object: bool, number: usize) -> usize {
    match (is_object, number) {
        (true, 1) => allocated(NODE),
        // Two nodes in the place of one, and one above them.
        (true, 12) => 2 * allocated(NODE) + LEADS_ON,
        (true, more) if more > 12 && more % AFTER_A_SPLIT == 0 => {
            // The nodes above come one for every few of these.
            allocated(NODE) + allocated(NODE + LEADS_ON) / AFTER_A_SPLIT
        }
        (true, _) => 0,
        // The first one makes room for four, and one that finds the list full for as many again.
        (false, 1) => allocated(4 * SLOT),
        (false, more) if more > 4 && (more - 1).is_power_of_two() => {
            allocated(2 * (more - 1) * SLOT) - allocated((more - 1) * SLOT)
        }
        (false, _) => 0,
    }
}

/// What the store of the process gives for so many bytes: with a few for itself, in steps of 16 and at least 32.
const fn allocated(bytes: usize) -> usize {
    match bytes {
        0 => 0,
        1..=24 => 32,
        more => (more + 8).next_multiple_of(16),
    }
}

#[cfg(test)]
mod tests;
