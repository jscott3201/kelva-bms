//! Whether the chain holds, and where it is broken.
//!
//! No operation of the API and no command calls this yet, and the node does not do so by itself.
//!
//! # One view for each number
//!
//! An entry and its side rows are read in one read transaction, so an entry that is appended meanwhile is there as a
//! whole or not at all. Where there is no entry, the same transaction says whether the journal ends there. It ends before
//! the next number is looked at. While a transaction goes on the write-ahead log cannot be emptied, and one for a whole
//! journal would let it grow by all that the node writes during the check. Nothing is lost by it: an entry that was
//! stored never changes.
//!
//! # A disk that fails
//!
//! An error of the disk ends the transaction in SQLite, and what is asked after it is of another moment. So every error
//! but that of a damaged page ends the call at once, and nothing counts that was found at the number where it came.
//!
//! # In pieces
//!
//! What a check does at a number depends on the [`ChainPlace`] and on the store alone. So it finds the same breaks however
//! often it ends and is called again.

mod place;

use std::fmt;
use std::time::Duration;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, Row, Statement};

pub use self::place::{Before, ChainPlace, NotAPlace, OpenBreak};
use super::bytes::{self, COVERED, Value};
use super::entry::{LONGEST_BODY, LONGEST_SUBJECT, MOST_OTHERS, Subject};
use super::numbers::{
    After, ENTRY, HIGHEST, NEXT_ENTRY, after, first_from, lowest_too_high, unless_damaged,
};
use super::{SHAPE, SUBJECT_SHAPE};
use crate::clock::Clock;
use crate::digest::Digest;
use crate::store::{Reader, StoreError};

/// What a column holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    Integer,
    Text,
    Digest,
}

/// The columns that the hash covers, in its order, and what each holds. A text can have the same bytes as an integer
/// or a blob, and the hash is the same then, so the type is looked at as well.
pub(super) const COLUMNS: [(&str, Holds); COVERED] = [
    ("sequence", Holds::Integer),
    ("previous_hash", Holds::Digest),
    ("at_utc_us", Holds::Integer),
    ("recorded_late", Holds::Integer),
    ("clock_trusted", Holds::Integer),
    ("start", Holds::Integer),
    ("boot", Holds::Text),
    ("boot_ns", Holds::Integer),
    ("source_utc_us", Holds::Integer),
    ("kind", Holds::Text),
    ("operation", Holds::Text),
    ("actor_kind", Holds::Text),
    ("actor", Holds::Text),
    ("actor_name", Holds::Text),
    ("actor_sponsor", Holds::Text),
    ("actor_session", Holds::Text),
    ("actor_origin", Holds::Text),
    ("actor_known", Holds::Text),
    ("subject", Holds::Text),
    ("subject_kind", Holds::Text),
    ("outcome", Holds::Text),
    ("reason", Holds::Text),
    ("body", Holds::Text),
];

/// The lowest number of a side row from this one on.
const NEXT_OTHER: &str =
    "SELECT sequence FROM base_journal_subject WHERE sequence >= ? ORDER BY sequence LIMIT 1";

/// The most breaks that one [check](check_chain) gives.
pub const MOST_BREAKS: usize = 100;

/// How many numbers of one break are tried where nothing says which entry is next.
const MOST_TRIES: u32 = 1_000_000;

/// An entry by its number and its hash. The one of the last entry stands for the whole journal up to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Its number.
    pub sequence: u64,
    /// Its hash.
    pub hash: Digest,
}

/// What a [check](check_chain) has found.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct Checked {
    /// Every break that ended in this call, in the order of their numbers.
    pub breaks: Vec<Break>,
    /// Where the next call goes on. It says whether a break is [open](Before::OpenBreak) there.
    pub place: ChainPlace,
    /// Why the call ended there.
    pub stopped: Stopped,
    /// The newest entry that this call has looked at and that has the hash of what it says. `None` when it came to none.
    ///
    /// The chain holds from the last break before it up to it, or from the place where the call began. Of what is before
    /// that break it says nothing.
    pub reached: Option<Head>,
}

/// Why a [check](check_chain) ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// The journal has no later entry. Or nothing says whether it has one, and then the last of its numbers that were tried
    /// belong to a break without a last number. The place is past all of them, so the next check begins anew.
    End,
    /// The time is up.
    Time,
    /// There are [`MOST_BREAKS`]. The last two of a journal are found together at its end. Where there is room for one of
    /// them, both are left to the next call.
    Breaks,
    /// The store did not let the check go on. The breaks and the place are of before that.
    Store(StoreError),
}

/// Some numbers in a row at which the chain is broken, all in the same way.
///
/// Whoever compares two checks takes a break of the second for a known one only where the first has an equal one, with the
/// same numbers, the same damage and the same hashes. Any other is new: a break that has grown by new damage has another
/// last number. One at the end of the journal grows with each appended entry that cannot be read either, such as behind a
/// damaged last page of the side rows, so it is new each time. No other one there grows when entries are appended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Break {
    /// Its first number. The first entry has 1, so one below that is of a row that no node has written.
    pub first: i64,
    /// Its last number. `None` when it is not known how far it goes: for rows whose number no entry can have, for what is
    /// found at the first number after the end, and where nothing said which entry is next.
    ///
    /// Of a page at the end that cannot be read it is the highest number that the index of the kinds has, and too low a one
    /// when that has lost some.
    pub last: Option<i64>,
    /// What is wrong.
    pub how: Damage,
    /// What tells it from another break at the same numbers. An entry that is altered a second time has other hashes. One
    /// that is missing or cannot be read has none, and neither have side rows, so there every other break looks the same.
    pub hashes: Option<Hashes>,
}

/// The hashes at a [`Break`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hashes {
    /// That of the entry, worked out from what it says now. When only the hash that is stored with it was altered, it is
    /// the one that the entry had before.
    pub entry: Digest,
    /// That of the entry before it, where the two do not follow one another: [`Damage::NotNext`].
    pub before: Option<Digest>,
}

impl Break {
    const fn at(number: i64, how: Damage, hashes: Hashes) -> Self {
        Self {
            first: number,
            last: Some(number),
            how,
            hashes: Some(hashes),
        }
    }

    const fn without_last(first: i64, how: Damage) -> Self {
        Self {
            first,
            last: None,
            how,
            hashes: None,
        }
    }
}

/// A number at which something is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken {
    /// The first number at which it is. The first entry has 1, so one below that is of a row that no node has written.
    pub sequence: i64,
    /// What is wrong there.
    pub how: Damage,
}

/// What can be wrong at one number of the journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    /// There is no entry with this number. When a [check](check_chain) says so, there is one with a higher number. Whoever asks
    /// for [one entry](super::entry_of_kind) hears it of a number past the end too.
    Missing,
    /// There is an entry, and it cannot be read: a value is of another type than its column, is no text, is empty, or
    /// is longer than any of an entry. Or the file is damaged there. Or no entry can have the number, which is below 1 or,
    /// for a [check](check_chain), above 2^52.
    Unreadable,
    /// The hash of the entry is not that of its columns and its side rows. One of them was altered, or the hash was.
    Altered,
    /// The entry has the hash of what it says, and does not follow the entry before it: that one has another hash than
    /// the one that is kept here. One of the two was written anew.
    NotNext,
    /// There is no entry with this number or a higher one, and there are side rows of one. Below 1, where no entry can
    /// be, the number is that of the side rows.
    WithoutEntry,
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let number = self.sequence;
        let what = match self.how {
            Damage::Missing => "is missing",
            Damage::Unreadable => "cannot be read",
            Damage::Altered => "was altered: it has not the hash of what it says",
            Damage::NotNext => "does not follow the one before it: that one has another hash",
            Damage::WithoutEntry if number < 1 => {
                let first = "and the first entry has the number 1";
                return write!(f, "the node journal has ids for an entry {number}, {first}");
            }
            Damage::WithoutEntry => {
                "is missing, and only ids that it or a later one named are there"
            }
        };
        write!(f, "the entry {number} of the node journal {what}")
    }
}

/// Looks at the chain from the place `from` on until `limit` has passed on `clock`, and names every break that it meets.
///
/// Begin at the [beginning](ChainPlace::BEGINNING). After any [end](Stopped) but that of the journal go on at the
/// [place](Checked::place) that this gives. At the [end of the journal](Stopped::End) begin anew, or go on there to look
/// at what is appended later. After a break without a last number at the end of the journal, begin anew. The time is
/// looked at after each number, and a call looks at one at least.
///
/// A place past the end of the journal gives [`Stopped::End`] and no break. So whoever goes on from the end does not hear
/// that the newest entries were cut off since, and what is appended in their place is not looked at up to that number.
/// Only a check from the beginning looks at it.
///
/// `reader` was [opened](crate::store::open_to_read) for the tables of [`SHAPE`] and [`SUBJECT_SHAPE`]. Others may append
/// meanwhile. The check keeps one entry in memory and at most [`MOST_BREAKS`] breaks.
///
/// # After a break
///
/// The next entry that can be read begins a new stretch of the chain. It has to have the hash of what it says, and what it
/// names as the hash of the entry before it is held against nothing, because the break before it is named already. So one
/// altered entry is one break, and a later one is another.
///
/// Numbers next to each other that are all missing, or that all cannot be read, are one break. It is given by the call
/// that comes to its end, and until then the place has it. After such a number the check looks at the lowest higher one
/// that the table or its index of the kinds has, and all numbers between the two belong to the same break. Where neither
/// can say one, or the table has an entry between the two, it tries one number after the other. After a million of these in
/// one break the break has no last number, and the check ends as at the end of the journal. Whoever went on from there
/// would be given another such break, where nothing is wrong, and would never come to what is appended.
///
/// # What no entry has
///
/// - Rows with a number below 1 are one break with the lowest of them. A check that begins at the beginning looks for
///   them. When its first number gives an error of the store, the next call gives this break once more.
/// - Rows with a number above 2^52, which only damage makes, are one break with the lowest of them. Until AIO-1057 the
///   entries that are appended after such a row have such numbers too, and are not looked at.
/// - Side rows without an entry are one break, at the first number after the end. So is a page there that cannot be read,
///   when nothing says which entries were on it.
/// - A side row whose number is none any more is one of the rows below 1, as 0, when it is the first of its table. When it
///   is the last it is one of those above 2^52, as 2^52 + 1, because SQLite sorts it after every number. The only one of
///   its table is both.
///
/// Whoever comes to the end of the journal looks for what is after it, each time anew. No other break goes past the end,
/// which is the highest number up to 2^52 in the last rows of the table and in its index of the kinds.
///
/// # What a check cannot show
///
/// A chain that holds says that nothing in it was altered on its own. Whoever can write to the file can also cut off
/// its newest entries, or write one anew with all that follow it, and what is left is a chain that holds. Only a
/// [`Head`] that was kept outside of the node shows either. So a check gives the last number and hash that it
/// [reached](Checked::reached), to be compared with such a head. When the head from outside is an older one, the
/// entry with its number has to have its hash.
///
/// An entry that somebody alters after the check has passed it is found by the next check from the beginning. So is a last
/// page that was damaged between two calls, when the entry before it is a break and the index of the kinds has lost those
/// on the page.
///
/// The check reads each entry by its number. Whether the indexes fit the tables and whether every row is in its place is a
/// question for SQLite's own `PRAGMA integrity_check`. An index of the kinds that cannot be read is not named, and then the
/// table alone says where the journal ends. Where both are damaged at once, some things are not shown:
///
/// - When both have lost the same newest entries, the journal looks like one that ends before them.
/// - When the index cannot be read and the table is out of order at two places, a good entry can be in a break.
/// - When the index has lost entries, and more than 64 numbers in a row cannot be read there, those that come after them
///   can be in the break, or be left out at the end of the index.
///
/// The index by subject has the number of every entry as well. The check does not look there.
pub fn check_chain(reader: &Reader, from: ChainPlace, limit: Duration, clock: &Clock) -> Checked {
    let until = clock.now().monotonic().saturating_add(limit);
    let is_over = || clock.now().monotonic() >= until;
    walk(reader, from, MOST_TRIES, is_over)
}

/// The same with another bound for the numbers that are tried, and until `is_over` says so, which is asked after each
/// number.
pub(super) fn walk(
    reader: &Reader,
    from: ChainPlace,
    most_tries: u32,
    is_over: impl FnMut() -> bool,
) -> Checked {
    let mut walk = Walk {
        most_tries,
        breaks: Vec::new(),
        place: from,
        reached: None,
    };
    let stopped = walk.go_on(reader, is_over);
    Checked {
        breaks: walk.breaks,
        place: walk.place,
        stopped: stopped.unwrap_or_else(Stopped::Store),
        reached: walk.reached,
    }
}

struct Walk {
    most_tries: u32,
    breaks: Vec<Break>,
    place: ChainPlace,
    reached: Option<Head>,
}

/// What comes of looking at one number.
struct Step {
    /// None, or one. At the end of the journal there can be two.
    breaks: Vec<Break>,
    /// Where to go on.
    place: ChainPlace,
    /// The entry with the number, once it is known that its hash is right.
    entry: Option<Head>,
    /// Whether the journal ends here.
    is_end: bool,
}

impl Step {
    fn to(next: i64, before: Before) -> Self {
        Self {
            breaks: Vec::new(),
            place: ChainPlace { next, before },
            entry: None,
            is_end: false,
        }
    }

    /// The break is over, and the number `next` was not looked at yet.
    fn past(found: Break, next: i64) -> Self {
        let mut step = Self::to(next, Before::Break);
        step.breaks.push(found);
        step
    }
}

impl Walk {
    fn go_on(
        &mut self,
        reader: &Reader,
        mut is_over: impl FnMut() -> bool,
    ) -> Result<Stopped, StoreError> {
        let mut entries = reader.prepare(Entries::of, why)?;
        if self.place == ChainPlace::BEGINNING {
            let below = reader.read(|view| {
                let below = below_the_first(view, entries.within(view))?;
                if below.is_some() {
                    check_shapes(view)?;
                }
                Ok::<_, StoreError>(below)
            })?;
            self.breaks.extend(below);
        }
        loop {
            let step = reader.read(|view| {
                let step = self.look(view, entries.within(view))?;
                let is_open = |place: ChainPlace| matches!(place.before, Before::OpenBreak(_));
                if !step.breaks.is_empty() || is_open(step.place) && !is_open(self.place) {
                    check_shapes(view)?;
                }
                Ok::<_, StoreError>(step)
            })?;
            if self.breaks.len() + step.breaks.len() > MOST_BREAKS {
                return Ok(Stopped::Breaks);
            }
            self.breaks.extend(step.breaks);
            self.place = step.place;
            self.reached = step.entry.or(self.reached);
            if step.is_end {
                return Ok(Stopped::End);
            }
            if self.breaks.len() == MOST_BREAKS {
                return Ok(Stopped::Breaks);
            }
            if is_over() {
                return Ok(Stopped::Time);
            }
        }
    }

    /// Looks at the number of the place.
    fn look(&self, view: &Connection, entries: &mut Entries<'_>) -> Result<Step, StoreError> {
        let ChainPlace { next, before } = self.place;
        let found = found_at(view, entries, self.place)?;
        if let Before::OpenBreak(OpenBreak { first, how, .. }) = before
            && !matches!(found, Found::Gone { how: same, .. } if same == how)
        {
            // It ends before this number, which is looked at once more after that. So the breaks come one by one.
            let last = Some(next - 1);
            let hashes = None;
            let ended = Break {
                first,
                last,
                how,
                hashes,
            };
            return Ok(Step::past(ended, next));
        }
        match found {
            Found::Entry { hash, not_after } => {
                let mut step = match not_after {
                    None => Step::to(next + 1, Before::Entry(hash)),
                    before => {
                        let hashes = Hashes {
                            entry: hash,
                            before,
                        };
                        Step::past(Break::at(next, Damage::NotNext, hashes), next + 1)
                    }
                };
                let sequence = next.unsigned_abs();
                step.entry = Some(Head { sequence, hash });
                Ok(step)
            }
            Found::Altered(entry) => {
                let hashes = Hashes {
                    entry,
                    before: None,
                };
                let altered = Break::at(next, Damage::Altered, hashes);
                Ok(Step::past(altered, next + 1))
            }
            Found::Gone { how, go_on, tried } => {
                let (first, before) = match before {
                    Before::OpenBreak(open) => (open.first, open.tried),
                    Before::Entry(_) | Before::Break => (next, 0),
                };
                let tried = tried.saturating_add(before);
                if tried < self.most_tries {
                    let open = OpenBreak { first, how, tried };
                    return Ok(Step::to(go_on, Before::OpenBreak(open)));
                }
                let mut step = Step::past(Break::without_last(first, how), go_on);
                step.breaks
                    .extend(too_high(view, &next_other(view, go_on)?)?);
                step.is_end = true;
                Ok(step)
            }
            Found::End { is_damaged } => {
                let mut step = Step::to(next, before);
                step.breaks = at_the_end(view, self.place, is_damaged)?;
                step.is_end = true;
                Ok(step)
            }
        }
    }
}

/// What there is at one number.
enum Found {
    /// An entry with this hash, which is right. When it does not follow the one before it, that one has the other hash.
    Entry {
        hash: Digest,
        not_after: Option<Digest>,
    },
    /// An entry that says something with this hash, which is not the one that it has.
    Altered(Digest),
    /// None that can be read. The number to look at next is `go_on`, and `tried` of them were counted up to there because
    /// nothing said which entry is next.
    Gone { how: Damage, go_on: i64, tried: u32 },
    /// The journal ends before it, or `is_damaged`: the table cannot be read from there on, and no break says so yet.
    End { is_damaged: bool },
}

fn found_at(
    view: &Connection,
    entries: &mut Entries<'_>,
    place: ChainPlace,
) -> Result<Found, StoreError> {
    let ChainPlace { next, before } = place;
    if next > HIGHEST {
        return Ok(Found::End { is_damaged: false });
    }
    let read = entries.look(next, |entry, is_right| {
        let hash = entry.hash;
        if !is_right {
            return Found::Altered(hash);
        }
        let [_, previous, ..] = &entry.columns;
        let not_after = match before {
            Before::Entry(before) if *previous != before.as_bytes().into() => Some(before),
            Before::Entry(_) | Before::Break | Before::OpenBreak(_) => None,
        };
        Found::Entry { hash, not_after }
    });
    let how = match read {
        Ok(Some(found)) => return Ok(found),
        Ok(None) => Damage::Missing,
        Err(NotRead::Damaged(how)) => how,
        Err(NotRead::Store(error)) => return Err(why(view, error)),
    };
    let store = |error| why(view, error);
    let (go_on, tried) = match after(view, next).map_err(store)? {
        After::End => return Ok(Found::End { is_damaged: false }),
        After::EndOfTheIndex => {
            // The page that cannot be read is named already when the entry before it was on it, unless that one was read
            // before the page was damaged. When it was read and altered, the place does not say so, and the page is named by
            // the next check from the beginning.
            let entry_before = unless_damaged(first_from(view, ENTRY, next - 1));
            let is_named =
                entry_before.map_err(store)?.is_none() && !matches!(before, Before::Entry(_));
            return Ok(Found::End {
                is_damaged: !is_named,
            });
        }
        After::Next(go_on) => (go_on, 0),
        After::NotKnown(go_on) => (go_on, u32::try_from(go_on - next).unwrap_or(u32::MAX)),
    };
    Ok(Found::Gone { how, go_on, tried })
}

/// What the lowest side row from a number on says of its own.
enum Other {
    Of(i64),
    /// It is no number: the byte that says so is damaged. SQLite sorts it after every number.
    NoNumber,
    /// The page with it is damaged.
    Unreadable,
    None,
}

fn next_other(view: &Connection, from: i64) -> Result<Other, StoreError> {
    match first_from(view, NEXT_OTHER, from) {
        Ok(Some(number)) => Ok(Other::Of(number)),
        Ok(None) => Ok(Other::None),
        Err(rusqlite::Error::InvalidColumnType(..)) => Ok(Other::NoNumber),
        Err(error) if is_of_a_page(&error) => Ok(Other::Unreadable),
        Err(error) => Err(why(view, error)),
    }
}

/// The rows with a number that no entry has, because the first one has 1.
fn below_the_first(
    view: &Connection,
    entries: &mut Entries<'_>,
) -> Result<Option<Break>, StoreError> {
    let entry = unless_damaged(first_from(view, NEXT_ENTRY, i64::MIN));
    let entry = entry.map_err(|error| why(view, error))?;
    let other = next_other(view, i64::MIN)?;
    let lowest = entry.flatten().filter(|first| *first < 1);
    if let Other::Of(first) = other
        && first < lowest.unwrap_or(1)
    {
        return Ok(Some(Break::without_last(first, Damage::WithoutEntry)));
    }
    if let Some(first) = lowest {
        return Ok(Some(Break::without_last(first, Damage::Unreadable)));
    }
    let is_named = match other {
        Other::NoNumber => false,
        // The page with the lowest numbers cannot be read. It is named with the number 1, unless that is on another one.
        _ if entry.is_none() || matches!(other, Other::Unreadable) => {
            match entries.read(1, |_| ()) {
                Err(NotRead::Store(error)) => return Err(why(view, error)),
                read => matches!(read, Err(NotRead::Damaged(Damage::Unreadable))),
            }
        }
        _ => true,
    };
    Ok((!is_named).then(|| Break::without_last(0, Damage::Unreadable)))
}

/// The rows with a number above those that an entry can have. A side row whose number is none, the `other` from the end of
/// the journal on, comes after all of these and is one of them.
fn too_high(view: &Connection, other: &Other) -> Result<Option<Break>, StoreError> {
    let lowest = lowest_too_high(view).map_err(|error| why(view, error))?;
    let lowest = lowest.or(matches!(other, Other::NoNumber).then_some(HIGHEST + 1));
    Ok(lowest.map(|first| Break::without_last(first, Damage::Unreadable)))
}

/// What there is although the journal ends before `end`: one break at the first number that is not there, whichever number
/// it is of, and the rows that are [`too_high`]. `is_damaged` is of [`Found::End`].
///
/// Side rows between two entries need no look of their own: the number of theirs that is missing is found first.
fn at_the_end(
    view: &Connection,
    end: ChainPlace,
    is_damaged: bool,
) -> Result<Vec<Break>, StoreError> {
    let other = next_other(view, end.next)?;
    let too_high = too_high(view, &other)?;
    let how = match other {
        _ if is_damaged => Some(Damage::Unreadable),
        // Those from the rows that are too high on belong to them.
        Other::Of(other) if too_high.is_none_or(|it| other < it.first) => {
            Some(Damage::WithoutEntry)
        }
        // To read the side rows of the last entry SQLite goes one row further. So this is named with that entry, unless
        // there is none, or it was read before the page was damaged.
        Other::Unreadable if matches!(end.before, Before::Entry(_)) => Some(Damage::Unreadable),
        _ => None,
    };
    let first = how.map(|how| Break::without_last(end.next, how));
    Ok(first.into_iter().chain(too_high).collect())
}

/// Asked before something is said to be damaged. When one of the tables has another shape than here, that is why, and no
/// entry is damaged.
fn check_shapes(reader: &Connection) -> Result<(), StoreError> {
    let mut shapes = [SHAPE, SUBJECT_SHAPE].into_iter();
    match shapes.find(|shape| shape.is_altered(reader)) {
        Some(shape) => Err(StoreError::OtherShape(shape.name)),
        None => Ok(()),
    }
}

/// Why a statement on the two tables failed with `error`.
pub(super) fn why(reader: &Connection, error: rusqlite::Error) -> StoreError {
    let is_the_side = SUBJECT_SHAPE.is_altered(reader);
    let shape = if is_the_side { SUBJECT_SHAPE } else { SHAPE };
    shape.why(reader, error)
}

/// Why an entry was not read.
#[derive(Debug)]
pub(super) enum NotRead {
    /// The entry itself.
    Damaged(Damage),
    /// The store, and nobody knows what the entry is like.
    Store(rusqlite::Error),
}

impl NotRead {
    /// What is wrong with the entry `sequence`, which was the one to be read.
    pub(super) fn at(self, reader: &Connection, sequence: i64) -> Result<Broken, StoreError> {
        match self {
            Self::Damaged(how) => check_shapes(reader).map(|()| Broken { sequence, how }),
            Self::Store(error) => Err(why(reader, error)),
        }
    }
}

impl From<Damage> for NotRead {
    fn from(how: Damage) -> Self {
        Self::Damaged(how)
    }
}

impl From<rusqlite::Error> for NotRead {
    fn from(error: rusqlite::Error) -> Self {
        if is_of_a_page(&error) {
            Self::Damaged(Damage::Unreadable)
        } else {
            Self::Store(error)
        }
    }
}

/// Whether a page of the file is damaged on which the answer should be.
pub(super) fn is_of_a_page(error: &rusqlite::Error) -> bool {
    error.sqlite_error_code() == Some(ErrorCode::DatabaseCorrupt)
}

/// An entry as the store has it. Its hash was worked out from the rest.
pub(super) struct Stored<'a> {
    /// The values of [`COLUMNS`].
    pub(super) columns: [Value<'a>; COVERED],
    /// Its side rows, in the order in which the hash takes them.
    pub(super) others: Vec<Subject>,
    pub(super) hash: Digest,
    /// How many bytes the hash covers.
    pub(super) size: usize,
}

/// Reads entries by their numbers.
pub(super) struct Entries<'a> {
    entry: Statement<'a>,
    others: Statement<'a>,
}

impl<'a> Entries<'a> {
    pub(super) fn of(reader: &'a Connection) -> rusqlite::Result<Self> {
        let columns = COLUMNS.map(|(name, _)| bounded(name, LONGEST_BODY));
        let (columns, hash) = (columns.join(", "), bounded("hash", LONGEST_BODY));
        let [id, kind] = ["subject", "subject_kind"].map(|name| bounded(name, LONGEST_SUBJECT));
        Ok(Self {
            entry: reader.prepare(&format!(
                "SELECT {columns}, {hash} FROM base_journal WHERE sequence = ?"
            ))?,
            others: reader.prepare(&format!(
                "SELECT {id}, {kind} FROM base_journal_subject WHERE sequence = ? ORDER BY subject"
            ))?,
        })
    }

    /// Gives `take` the entry with this number, once it is known that its hash is right. `None` when there is no such
    /// entry. The caller has a read transaction, so that the entry and its side rows are of one moment.
    pub(super) fn read<T>(
        &mut self,
        sequence: i64,
        take: impl FnOnce(&Stored<'_>) -> T,
    ) -> Result<Option<T>, NotRead> {
        let read = self.look(sequence, |entry, is_right| is_right.then(|| take(entry)))?;
        match read {
            Some(None) => Err(Damage::Altered.into()),
            Some(taken) => Ok(taken),
            None => Ok(None),
        }
    }

    /// The same for an entry with any hash. `take` hears whether it is the right one, and [`Stored::hash`] is the right one
    /// all the same.
    fn look<T>(
        &mut self,
        sequence: i64,
        take: impl FnOnce(&Stored<'_>, bool) -> T,
    ) -> Result<Option<T>, NotRead> {
        let mut rows = self.entry.query([sequence])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        if sequence < 1 {
            return Err(Damage::Unreadable.into());
        }
        let columns = columns_of(row)?;
        let others = others_of(&mut self.others, sequence)?;
        let bytes = bytes::of(&columns, &others);
        let hash = Digest::of(&bytes);
        let is_right = row.get_ref(COVERED)? == ValueRef::Blob(hash.as_bytes());
        let entry = Stored {
            columns,
            others,
            hash,
            size: bytes.len(),
        };
        Ok(Some(take(&entry, is_right)))
    }
}

/// The column `name`, or a number in the place of a text or a blob that has more than `most` bytes. That is of the wrong
/// type for its column, and SQLite does not load what is too long.
fn bounded(name: &str, most: usize) -> String {
    format!("iif(octet_length({name}) > {most}, 0, {name})")
}

fn columns_of<'a>(row: &'a Row<'_>) -> Result<[Value<'a>; COVERED], NotRead> {
    let mut columns = [const { Value::Missing }; COVERED];
    for (place, (column, (_, holds))) in columns.iter_mut().zip(COLUMNS).enumerate() {
        *column = match (row.get_ref(place)?, holds) {
            (ValueRef::Null, _) => Value::Missing,
            (ValueRef::Integer(number), Holds::Integer) => number.into(),
            (ValueRef::Blob(digest), Holds::Digest) if !digest.is_empty() => Value::Blob(digest),
            (stored, Holds::Text) => text_of(stored)?.into(),
            _ => return Err(Damage::Unreadable.into()),
        };
    }
    Ok(columns)
}

fn others_of(rows: &mut Statement<'_>, sequence: i64) -> Result<Vec<Subject>, NotRead> {
    let mut rows = rows.query([sequence])?;
    let mut others = Vec::new();
    while let Some(row) = rows.next()? {
        if others.len() == MOST_OTHERS {
            return Err(Damage::Unreadable.into());
        }
        let (id, kind) = (text_of(row.get_ref(0)?)?, text_of(row.get_ref(1)?)?);
        others.push(Subject::as_stored(id.to_owned(), kind.to_owned()));
    }
    Ok(others)
}

/// No node writes an empty text. In a CSV it would be the same as a missing one.
fn text_of(stored: ValueRef<'_>) -> Result<&str, Damage> {
    match stored {
        ValueRef::Text(text) if !text.is_empty() => {
            std::str::from_utf8(text).map_err(|_| Damage::Unreadable)
        }
        _ => Err(Damage::Unreadable),
    }
}
