//! Which numbers the entries have, by the table and by its index of the kinds.
//!
//! One damaged row can put the table out of order. SQLite looks for a place by halves, so then its answer to which entry
//! is next, or which is the last, can be wrong and look like a right one. What is here says where such an answer counts.

use std::cmp::Ordering;

use rusqlite::{Connection, OptionalExtension, params_from_iter};

use super::check::{is_of_a_page, why};
use crate::store::StoreError;

/// The highest number that an entry can have. A higher one comes only from damage.
pub(super) const HIGHEST: i64 = 1 << 52;

/// How many rows, or numbers, are looked at one after the other where those of a page of the file can be out of order: at
/// the end of the table, and after a damaged entry. So many are also looked at behind a page that cannot be read. That is
/// three pages of the smallest entries.
const OUT_OF_ORDER: u8 = 64;

/// The lowest number of an entry from this one on, by the primary key.
pub(super) const NEXT_ENTRY: &str =
    "SELECT sequence FROM base_journal WHERE sequence >= ? ORDER BY sequence LIMIT 1";

/// This number, when an entry has it.
pub(super) const ENTRY: &str = "SELECT sequence FROM base_journal WHERE sequence = ?";

/// The nearest entry before a number.
const ENTRY_BEFORE: &str =
    "SELECT sequence FROM base_journal WHERE sequence < ? ORDER BY sequence DESC LIMIT 1";

/// The highest numbers of the table, from its end. When each is not higher than the one after it here, the rows are out
/// of order.
const LAST_ROWS: &str = "SELECT sequence FROM base_journal ORDER BY sequence DESC LIMIT ?";

/// The same without the numbers above [`HIGHEST`], which is the second value.
const LAST_ROWS_THAT_COUNT: &str =
    "SELECT sequence FROM base_journal WHERE sequence <= ?2 ORDER BY sequence DESC LIMIT ?1";

/// Asks the index of the kinds for something of `each.kind`. It takes one step for each different kind: about 10 ms for
/// 20,000 of them.
///
/// Each step asks for a higher kind than the last. SQLite compares every kind that it gives here with that one, so none
/// comes a second time while each record of the index is whole, in whatever order they are. It compares a damaged record
/// by other bytes than those that it gives back, so then one kind can come again and again. `UNION` ends that, and
/// `UNION ALL` would go on for ever.
macro_rules! of_each_kind {
    ($asks:literal) => {
        concat!(
            "WITH RECURSIVE each (kind) AS (
    SELECT min(kind) FROM base_journal
    UNION
    SELECT (SELECT min(kind) FROM base_journal WHERE kind > each.kind) FROM each WHERE kind IS NOT NULL
)
SELECT ",
            $asks,
            " FROM each"
        )
    };
}

/// The highest number out of the index, for a table whose end cannot be trusted. It is asked at each page, for as long as
/// the end of the table is damaged.
const NEWEST_BY_KIND: &str =
    of_each_kind!("max((SELECT max(sequence) FROM base_journal WHERE kind = each.kind))");

/// The highest number of each kind that is not above this one.
const HIGHEST_OF_EACH_KIND: &str = of_each_kind!(
    "(SELECT max(sequence) FROM base_journal WHERE kind = each.kind AND sequence <= ?)"
);

/// The lowest number of each kind that is above this one.
const NEXT_OF_EACH_KIND: &str = of_each_kind!(
    "(SELECT min(sequence) FROM base_journal WHERE kind = each.kind AND sequence > ?)"
);

pub(super) fn first_from(
    moment: &Connection,
    question: &str,
    from: i64,
) -> rusqlite::Result<Option<i64>> {
    let found = moment.query_row(question, [from], |row| row.get(0));
    found.optional()
}

/// What was found. `None` when a page of the file is damaged on which the answer should be, and any other error stays one.
/// What is asked for here is always the number of a row, also out of an index. SQLite itself says of one that is no number
/// that its page is damaged.
pub(super) fn unless_damaged<T>(found: rusqlite::Result<T>) -> rusqlite::Result<Option<T>> {
    match found {
        Ok(found) => Ok(Some(found)),
        Err(error) if is_of_a_page(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Gives `take` each number that `question` finds, up to an error. Where there is none it finds nothing.
fn each_number(
    moment: &Connection,
    question: &str,
    values: &[i64],
    mut take: impl FnMut(i64),
) -> rusqlite::Result<()> {
    let mut question = moment.prepare(question)?;
    let mut rows = question.query(params_from_iter(values))?;
    while let Some(row) = rows.next()? {
        if let Some(number) = row.get(0)? {
            take(number);
        }
    }
    Ok(())
}

/// The numbers of the last [`OUT_OF_ORDER`] rows, from the end of the table back, and how reading them ended. An error
/// cuts off older ones only.
fn last_rows(moment: &Connection) -> (Vec<i64>, rusqlite::Result<()>) {
    let mut numbers = Vec::new();
    let values = [OUT_OF_ORDER.into()];
    let ended = each_number(moment, LAST_ROWS, &values, |number| numbers.push(number));
    (numbers, ended)
}

/// What the table says of the entries after a number.
pub(super) enum Behind {
    /// The next one has this number.
    Entry(i64),
    /// There is none, up to the highest that was asked for.
    Nothing,
    /// There are rows, and their order does not say which is next.
    OutOfOrder,
    /// It was not read.
    Failed(rusqlite::Error),
}

/// Looks in the table for the next entry after `damaged` and up to `newest`. The number beside it is the last one, from
/// `damaged` on, of which it is known that no entry can be read there: `damaged` itself, or a later one that no entry has.
pub(super) fn behind(moment: &Connection, damaged: i64, newest: i64) -> (i64, Behind) {
    let mut last = damaged;
    // SQLite finds a row by its number also where it does not say which one is next.
    for number in (damaged..newest).take(OUT_OF_ORDER.into()) {
        let number = number + 1;
        match first_from(moment, ENTRY, number) {
            Ok(None) => last = number,
            Ok(Some(_)) => return (last, Behind::Entry(number)),
            Err(error) => return (last, Behind::Failed(error)),
        }
    }
    let next = match first_from(moment, NEXT_ENTRY, last.saturating_add(1)) {
        // A table whose rows are out of order can answer with any number. Whoever went on from a lower one would come
        // here again.
        Ok(Some(next)) if next <= last => return (last, Behind::OutOfOrder),
        Ok(Some(next)) if next <= newest => next,
        Ok(_) => return (last, Behind::Nothing),
        Err(error) => return (last, Behind::Failed(error)),
    };
    // The way back from it has to lead to before `last`, which no entry has. Otherwise there is an entry between the two,
    // or the rows are out of order.
    let found = match first_from(moment, ENTRY_BEFORE, next) {
        Ok(before) if before.is_none_or(|before| before < last) => Behind::Entry(next),
        Ok(_) => Behind::OutOfOrder,
        Err(error) => Behind::Failed(error),
    };
    (last, found)
}

/// The highest number of any entry, and 0 when there is none.
///
/// It knows nothing of [`HIGHEST`] yet: AIO-1057 moves the reader to [`end`], and this goes.
pub(super) fn newest(moment: &Connection) -> Result<i64, StoreError> {
    let (numbers, ended) = last_rows(moment);
    // One row alone cannot show that it is in order.
    let are_enough = ended.is_ok() || numbers.len() > 1;
    let last = numbers.first().copied();
    if are_enough
        && last.is_none_or(|last| last > 0)
        && numbers.is_sorted_by(|last, before| last > before)
    {
        return Ok(last.unwrap_or(0));
    }
    // The end of the table cannot be read, or it has another number than it had. What is before it can be read, and the
    // index says where to stop.
    match moment.query_row(NEWEST_BY_KIND, [], |row| row.get::<_, Option<i64>>(0)) {
        // Somebody can have written a row with a number that no entry has.
        Ok(newest) => Ok(newest.unwrap_or(0).max(0)),
        // Then only the rows are left. While the last one is the highest, another one can be out of its place. When
        // another one is higher, either that one was raised or the last one was lowered, and nothing says which. The
        // newest entry could be left out without a word, so it stays an error.
        Err(error) => {
            let is_highest = |last: &i64| numbers[1..].iter().all(|other| other < last);
            let last = last.filter(|last| are_enough && *last > 0 && is_highest(last));
            last.ok_or_else(|| why(moment, error))
        }
    }
}

/// The end of the journal.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct End {
    /// The highest number from 1 to [`HIGHEST`] that the last rows of the table or its index of the kinds have, and 0 when
    /// they have none. Where one of the two cannot be read to its end, what was read of it counts.
    pub(super) highest: i64,
    /// Whether the table says that there is none above it.
    is_known_by_the_table: bool,
    /// Whether one of the two says so. Otherwise there can be a higher one.
    pub(super) is_known: bool,
    /// The numbers of the last rows, as they lie in the table.
    last_rows: Vec<i64>,
}

/// Where the journal ends, as `docs/design/data-and-service-patterns.md` says under "After damage".
///
/// The check of the chain asks this. AIO-1057 moves the reader and [`append`](super::append) here as well, which go by
/// [`newest`] and by the last row alone until then.
pub(super) fn end(moment: &Connection) -> rusqlite::Result<End> {
    let (mut last_rows, mut ended) = last_rows(moment);
    if !last_rows.is_empty() && last_rows.iter().all(|number| *number > HIGHEST) {
        // Entries that were appended after a row with such a number have one as well.
        last_rows.clear();
        let values = [OUT_OF_ORDER.into(), HIGHEST];
        let push = |number| last_rows.push(number);
        ended = each_number(moment, LAST_ROWS_THAT_COUNT, &values, push);
    }
    let is_read = unless_damaged(ended)?.is_some();
    let counting = last_rows.iter().filter(|number| **number <= HIGHEST);
    let counting: Vec<i64> = counting.copied().collect();
    // As in `newest`: one row alone does not show that it is in order, and one that is not the highest can have been
    // lowered.
    let is_known_by_the_table = match *counting {
        [] => is_read,
        [last, ref others @ ..] => {
            (is_read || !others.is_empty()) && last > 0 && others.iter().all(|other| *other < last)
        }
    };
    let by_kind = by_kind(
        moment,
        HIGHEST_OF_EACH_KIND,
        HIGHEST,
        Ordering::is_le,
        i64::max,
    )?;
    let highest = counting.into_iter().chain(by_kind.number).max();
    Ok(End {
        highest: highest.map_or(0, |highest| highest.max(0)),
        is_known_by_the_table,
        is_known: is_known_by_the_table || by_kind.is_sure,
        last_rows,
    })
}

/// What the index of the kinds says.
struct ByKind {
    /// The number, by those kinds that could be read.
    number: Option<i64>,
    /// Whether the index was read to its end, and gave nothing that was not asked for.
    is_sure: bool,
}

/// Asks the index of the kinds `question` with `value`, and takes the one of all the answers that `pick` leaves.
///
/// SQLite does not compare the number that it gives with the one that it was asked for, and in a damaged record of an
/// index they differ. So a number counts only where `is_asked_for` holds for its order beside `value`.
fn by_kind(
    moment: &Connection,
    question: &str,
    value: i64,
    is_asked_for: impl Fn(Ordering) -> bool,
    pick: impl Fn(i64, i64) -> i64,
) -> rusqlite::Result<ByKind> {
    let (mut found, mut are_asked_for) = (None, true);
    let ended = each_number(moment, question, &[value], |number| {
        if is_asked_for(number.cmp(&value)) {
            found = Some(found.map_or(number, |found| pick(found, number)));
        } else {
            are_asked_for = false;
        }
    });
    let is_read = unless_damaged(ended)?.is_some();
    Ok(ByKind {
        number: found,
        is_sure: is_read && are_asked_for,
    })
}

/// The lowest number above `number` by the index of the kinds.
fn next_by_kind(moment: &Connection, number: i64) -> rusqlite::Result<ByKind> {
    let is_above = Ordering::is_gt;
    by_kind(moment, NEXT_OF_EACH_KIND, number, is_above, i64::min)
}

/// Where to look after a number at which no entry can be read.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum After {
    /// The number itself is past the end of the journal.
    End,
    /// The same by the index of the kinds alone. The table cannot be read there, so it can have entries from this number on
    /// that the index has lost. None of the next [`OUT_OF_ORDER`] numbers has one that can be found.
    EndOfTheIndex,
    /// At the lowest higher number that the table or its index of the kinds has, where the table has no entry between the
    /// two. After the last entry it is the number that comes next.
    Next(i64),
    /// At this one, because neither can say a higher one, or because the table has an entry before the one that the index
    /// says, or after the last one that it has. The table has none of those that are left out.
    NotKnown(i64),
}

/// Where to look after `number`, at which no entry can be read. It is always a higher one.
pub(super) fn after(moment: &Connection, number: i64) -> rusqlite::Result<After> {
    let by_kind = next_by_kind(moment, number)?;
    // No other can be lower.
    if by_kind.number == Some(number + 1) && number < HIGHEST {
        return Ok(After::Next(number + 1));
    }
    let end = end(moment)?;
    let mut up_to = if end.is_known { end.highest } else { HIGHEST };
    if number > up_to {
        if end.is_known_by_the_table {
            return Ok(After::End);
        }
        // An index that has lost records can be read to its end like a whole one.
        match unless_damaged(first_from(moment, NEXT_ENTRY, number))? {
            Some(next) if next.is_none_or(|next| next > HIGHEST) => return Ok(After::End),
            Some(_) => up_to = HIGHEST,
            None if is_one_near(moment, number, HIGHEST + 1)? => up_to = HIGHEST,
            None => return Ok(After::EndOfTheIndex),
        }
    }
    let (last, behind) = behind(moment, number, up_to);
    let (in_the_table, is_known_by_the_table) = match behind {
        Behind::Entry(next) => (Some(next), true),
        Behind::Nothing => (None, true),
        Behind::OutOfOrder => (None, false),
        Behind::Failed(error) => {
            unless_damaged::<()>(Err(error))?;
            (None, false)
        }
    };
    // Where both are damaged, what one of them still says can be behind entries that can be read. So it is not taken.
    if is_known_by_the_table || by_kind.is_sure {
        let last_rows = end.last_rows.into_iter().filter(|it| *it > number);
        let all = last_rows.chain(in_the_table).chain(by_kind.number);
        match all.filter(|it| *it <= HIGHEST).min() {
            Some(next) if in_the_table.is_some() || next == number + 1 => {
                return Ok(After::Next(next));
            }
            // An index that was read to its end can still say a wrong number, or have lost the right one. So the table is
            // asked for the way back. Where that cannot be read either, only an entry nearby speaks against the number.
            Some(next) => {
                let is_next = match unless_damaged(first_from(moment, ENTRY_BEFORE, next))? {
                    Some(before) => before.is_none_or(|before| before <= number),
                    None => !is_one_near(moment, number, next)?,
                };
                if is_next {
                    return Ok(After::Next(next));
                }
            }
            None if end.is_known && number == end.highest => return Ok(After::Next(number + 1)),
            None => (),
        }
    }
    Ok(After::NotKnown(last + 1))
}

/// Whether the table has an entry with one of the next [`OUT_OF_ORDER`] numbers after `number` and below `before`. SQLite
/// finds one by its number also behind a page that cannot be read.
fn is_one_near(moment: &Connection, number: i64, before: i64) -> rusqlite::Result<bool> {
    for near in (number + 1..before).take(OUT_OF_ORDER.into()) {
        if unless_damaged(first_from(moment, ENTRY, near))?
            .flatten()
            .is_some()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The lowest number above [`HIGHEST`] that a row has, by the table or by its index of the kinds.
pub(super) fn lowest_too_high(moment: &Connection) -> rusqlite::Result<Option<i64>> {
    let (mut numbers, ended) = last_rows(moment);
    unless_damaged(ended)?;
    let next = first_from(moment, NEXT_ENTRY, HIGHEST + 1);
    numbers.extend(unless_damaged(next)?.flatten());
    numbers.extend(next_by_kind(moment, HIGHEST)?.number);
    Ok(numbers.into_iter().filter(|it| *it > HIGHEST).min())
}
