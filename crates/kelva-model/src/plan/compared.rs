//! Two values beside each other as text, so that whoever reads it sees in what they differ.
//!
//! Anybody can write a long value, to hide a difference at its end or to make the plan long. So what is shown of one has
//! a bound, and it is taken from around the first difference: what is left out is what both have. Where that is not
//! enough, the text says how much is left out and that the two differ there.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::canonical;
use crate::value::spelled_out;

/// The most characters of a value that are shown. The plan itself has all of it.
const LONGEST_SHOWN: usize = 200;

/// The same for a list of plain values, of which each can be the one that matters. The rights of a role are such a list,
/// and there are dozens of rights.
const LONGEST_LIST: usize = 2_000;

/// Two values as text. Both have the same one only when the values are the same or cannot be shown.
pub(super) struct Compared {
    /// The left one.
    pub(super) left: String,
    /// The right one.
    pub(super) right: String,
    /// What the right list has and the left one does not, and the other way round, to stand behind it. It is empty when
    /// they are the same, or no lists of plain values.
    pub(super) change: String,
}

pub(super) fn compared(left: Option<&Value>, right: Option<&Value>) -> Compared {
    let change = change_of(left, right);
    let (left, right) = match (text(left), text(right)) {
        (Ok((one, _)), Ok((other, _)))
            if change.is_some() && [&one, &other].iter().any(|it| is_long(it, LONGEST_SHOWN)) =>
        {
            (count(left), count(right))
        }
        (Ok((left, longest)), Ok((right, other))) => both(&left, &right, longest.max(other)),
        (left, right) => {
            let of = |side: Side| {
                side.map_or_else(str::to_owned, |(text, longest)| {
                    start_of(&text, longest, |_| "")
                })
            };
            (of(left), of(right))
        }
    };
    Compared {
        left,
        right,
        change: change.unwrap_or_default(),
    }
}

/// `value` as text, for a place with nothing beside it that it could differ from.
pub(super) fn alone(value: &Value) -> String {
    compared(Some(value), None).left
}

/// The canonical text of a value with the most of it that may be shown, or what stands there for one without.
type Side = Result<(String, usize), &'static str>;

fn text(value: Option<&Value>) -> Side {
    let value = value.ok_or("nothing")?;
    let longest = if plain(value).is_some() {
        LONGEST_LIST
    } else {
        LONGEST_SHOWN
    };
    // Everything in a plan was read from a canonical text. If that is ever not so, nobody takes the value for an empty
    // one.
    let text = canonical::write(value).map_err(|_| "a value that cannot be shown")?;
    Ok((text, longest))
}

/// The texts of the values in a list that has no list and no object in it.
fn plain(value: &Value) -> Option<Vec<String>> {
    let values = value.as_array()?.iter();
    let values = values.map(|value| match value {
        Value::Array(_) | Value::Object(_) => None,
        value => canonical::write(value).ok(),
    });
    values.collect()
}

fn count(list: Option<&Value>) -> String {
    match list.and_then(Value::as_array).map_or(0, Vec::len) {
        1 => "1 value".to_owned(),
        count => format!("{count} values"),
    }
}

fn is_long(text: &str, longest: usize) -> bool {
    text.chars().nth(longest).is_some()
}

/// Each of the two from the same place on, with the first difference in it.
fn both(left: &str, right: &str, longest: usize) -> (String, String) {
    let is_cut = is_long(left, longest) || is_long(right, longest);
    if left == right && is_cut {
        return (start_of(left, longest, |_| ""), "the same".to_owned());
    }
    let mut pairs = left.char_indices().zip(right.chars());
    let differs = pairs.find(|((_, one), other)| one != other);
    let differs = differs.map_or(left.len().min(right.len()), |((at, _), _)| at);
    let ends = left[differs..]
        .chars()
        .rev()
        .zip(right[differs..].chars().rev());
    let ends = ends.take_while(|(one, other)| one == other);
    let same_at_the_end: usize = ends.map(|(one, _)| one.len_utf8()).sum();

    let mut before = left[..differs].char_indices().rev();
    let start = before.nth(longest / 2 - 1).filter(|_| is_cut);
    let start = start.map_or(0, |(at, _)| at);
    let what = |left_out| {
        if left_out <= same_at_the_end {
            ", the same in both"
        } else {
            ", and it differs there"
        }
    };
    let of = |text: &str| {
        let shown = start_of(&text[start..], longest, what);
        match start {
            0 => shown,
            _ => format!("({} left out, the same in both) ...{shown}", bytes(start)),
        }
    };
    (of(left), of(right))
}

/// The first characters of `text`. If that is not all of it, there is also how many bytes are left out, and what `what`
/// says of them.
fn start_of(text: &str, longest: usize, what: impl Fn(usize) -> &'static str) -> String {
    let Some((end, _)) = text.char_indices().nth(longest) else {
        return spelled_out(text, &[]);
    };
    let left_out = text.len() - end;
    let shown = spelled_out(&text[..end], &[]);
    format!(
        "{shown}... ({} left out{})",
        bytes(left_out),
        what(left_out)
    )
}

fn bytes(count: usize) -> String {
    match count {
        1 => "1 byte".to_owned(),
        count => format!("{count} bytes"),
    }
}

/// `None` when the two are the same, when one is no list of plain values, and when one of these is too long to be named.
fn change_of(left: Option<&Value>, right: Option<&Value>) -> Option<String> {
    let (left, right) = (plain(left?)?, plain(right?)?);
    let (gone, kept) = apart(&left, &right);
    let (added, stayed) = apart(&right, &left);
    let mut says = Vec::new();
    if !added.is_empty() {
        says.push(format!("added {}", named(&added)?));
    }
    if !gone.is_empty() {
        says.push(format!("taken away {}", named(&gone)?));
    }
    if kept != stayed {
        let order = if says.is_empty() {
            "only the order differs"
        } else {
            "the others are in another order"
        };
        says.push(order.to_owned());
    }
    (!says.is_empty()).then(|| format!(" ({})", says.join("; ")))
}

/// Those of `values` that `others` has not, or not as often, and then the rest.
fn apart<'a>(values: &'a [String], others: &[String]) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut left = BTreeMap::new();
    for other in others {
        *left.entry(other.as_str()).or_insert(0_usize) += 1;
    }
    let values = values.iter().map(String::as_str);
    values.partition(|value| match left.get_mut(value) {
        Some(count) if *count > 0 => {
            *count -= 1;
            false
        }
        _ => true,
    })
}

/// As many of these as may be shown, each of them whole, and how many more there are.
fn named(values: &[&str]) -> Option<String> {
    let mut room = LONGEST_LIST;
    let fits = values.iter().take_while(|value| {
        let rest = room.checked_sub(value.chars().count());
        room = rest.unwrap_or_default();
        rest.is_some()
    });
    let shown: Vec<_> = fits.map(|value| spelled_out(value, &[])).collect();
    let more = values.len() - shown.len();
    match (shown.len(), more) {
        (0, _) => None,
        (_, 0) => Some(shown.join(", ")),
        _ => Some(format!("{} and {more} more", shown.join(", "))),
    }
}
