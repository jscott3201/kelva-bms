//! Two values beside each other as text, so that whoever reads it sees in what they differ.
//!
//! Anybody can write a long value, to hide a difference at its end or to make the plan long. So what is shown of one has
//! a bound, and it is taken from around the first difference: what is left out is what both have. Where that is not
//! enough, the text says how much is left out and that the two differ there.
//!
//! A list of plain values has no such bound, because each of them can be the one that matters: the rights of a role are
//! such a list. A row has 64 KiB at most, and so has a list in it.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::canonical;
use crate::value::spelled_out;

/// The most characters that are shown of a value, but for a list of plain values. The plan itself has all of it.
const LONGEST_SHOWN: usize = 200;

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
    let (left, right) = match (Text::of(left), Text::of(right)) {
        (Ok(one), Ok(other)) if change.is_some() && (one.is_long() || other.is_long()) => {
            (count(left), count(right))
        }
        (Ok(left), Ok(right)) => both(&left, &right),
        (left, right) => {
            let of = |side: Result<Text, &str>| side.map_or_else(str::to_owned, |it| it.alone());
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

/// A value in its canonical text.
struct Text {
    text: String,
    /// Whether it is a list of plain values. Nothing of one is left out.
    is_list: bool,
}

impl Text {
    /// Or what stands there for a value that has no text.
    fn of(value: Option<&Value>) -> Result<Self, &'static str> {
        let value = value.ok_or("nothing")?;
        // Everything in a plan was read from a canonical text. If that is ever not so, nobody takes the value for an
        // empty one.
        let text = canonical::write(value).map_err(|_| "a value that cannot be shown")?;
        let is_list = plain(value).is_some();
        Ok(Self { text, is_list })
    }

    fn is_long(&self) -> bool {
        self.text.chars().nth(LONGEST_SHOWN).is_some()
    }

    fn alone(&self) -> String {
        self.part(0, self.text.len(), |_| "")
    }

    /// What is shown of it from the byte `start` on. A character at `differs` that is not of ASCII is spelled out, because
    /// another one, or two, can look like it. `what` says what those bytes at the end are that are left out.
    fn part(&self, start: usize, differs: usize, what: impl Fn(usize) -> &'static str) -> String {
        let start = if self.is_list { 0 } else { start };
        let mut behind = self.text[start..].char_indices().skip(LONGEST_SHOWN);
        let end = behind.next().filter(|_| !self.is_list);
        let end = end.map_or(self.text.len(), |(at, _)| start + at);
        let (before, rest) = self.text[start..end].split_at(differs.min(end) - start);

        let mut shown = match start {
            0 => String::new(),
            _ => format!("({} left out, the same in both) ...", bytes(start)),
        };
        shown.push_str(&spelled_out(before, &[]));
        let mut rest = rest.chars();
        if let Some(first) = rest.clone().next().filter(|first| !first.is_ascii()) {
            shown.extend(first.escape_default());
            rest.next();
        }
        shown.push_str(&spelled_out(rest.as_str(), &[]));
        match self.text.len() - end {
            0 => shown,
            left_out => format!(
                "{shown}... ({} left out{})",
                bytes(left_out),
                what(left_out)
            ),
        }
    }
}

/// Each of the two from the same place on, with the first difference in it.
fn both(left: &Text, right: &Text) -> (String, String) {
    let (one, other) = (&*left.text, &*right.text);
    if one == other && left.is_long() {
        return (left.alone(), "the same".to_owned());
    }
    let mut pairs = one.char_indices().zip(other.chars());
    let differs = pairs.find(|((_, one), other)| one != other);
    let differs = differs.map_or(one.len().min(other.len()), |((at, _), _)| at);
    let ends = one[differs..]
        .chars()
        .rev()
        .zip(other[differs..].chars().rev());
    let ends = ends.take_while(|(one, other)| one == other);
    let same_at_the_end: usize = ends.map(|(one, _)| one.len_utf8()).sum();

    let is_cut = left.is_long() || right.is_long();
    let mut before = one[..differs].char_indices().rev();
    let start = before.nth(LONGEST_SHOWN / 2 - 1).filter(|_| is_cut);
    let start = start.map_or(0, |(at, _)| at);
    let what = |left_out| {
        if left_out <= same_at_the_end {
            ", the same in both"
        } else {
            ", and it differs there"
        }
    };
    (
        left.part(start, differs, what),
        right.part(start, differs, what),
    )
}

fn bytes(count: usize) -> String {
    match count {
        1 => "1 byte".to_owned(),
        count => format!("{count} bytes"),
    }
}

fn count(list: Option<&Value>) -> String {
    match list.and_then(Value::as_array).map_or(0, Vec::len) {
        1 => "1 value".to_owned(),
        count => format!("{count} values"),
    }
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

/// `None` when the two are the same, and when one is no list of plain values.
fn change_of(left: Option<&Value>, right: Option<&Value>) -> Option<String> {
    let (left, right) = (plain(left?)?, plain(right?)?);
    if left == right {
        return None;
    }
    let (gone, added) = (without(&left, &right), without(&right, &left));
    let mut says = Vec::new();
    if !added.is_empty() {
        says.push(format!("added {}", named(&added)));
    }
    if !gone.is_empty() {
        says.push(format!("taken away {}", named(&gone)));
    }
    if longest_in_both(&left, &right) < left.len() - gone.len() {
        let order = if says.is_empty() {
            "only the order differs"
        } else {
            "the others are in another order"
        };
        says.push(order.to_owned());
    }
    Some(format!(" ({})", says.join("; ")))
}

/// Those of `values` that `others` has not, or not as often.
fn without<'a>(values: &'a [String], others: &[String]) -> Vec<&'a str> {
    let mut left = BTreeMap::new();
    for other in others {
        *left.entry(other.as_str()).or_insert(0_usize) += 1;
    }
    let mut values: Vec<_> = values.iter().map(String::as_str).collect();
    values.retain(|value| match left.get_mut(value) {
        Some(count) if *count > 0 => {
            *count -= 1;
            false
        }
        _ => true,
    });
    values
}

/// All of these, with every character spelled out that is not of ASCII or cannot be seen: what it could be taken for does
/// not stand beside it here.
fn named(values: &[&str]) -> String {
    let mut shown = String::new();
    for ch in values.join(", ").chars() {
        match ch {
            ' '..='~' => shown.push(ch),
            ch => shown.extend(ch.escape_default()),
        }
    }
    shown
}

/// How many values are in both lists in the same order, when as few as can be are taken out of each.
///
/// This is the longest common subsequence, for 64 values of `left` in one step: a bit of `open` is 0 where one more has
/// been found. So two lists of 32,000 values, the most that a row has room for, take 16 million steps and not a
/// thousand million.
fn longest_in_both(left: &[String], right: &[String]) -> usize {
    // Of each value the words with a bit where the value is. A list can have thousands that are there only once.
    let mut places = BTreeMap::<_, Vec<(usize, u64)>>::new();
    for (at, value) in left.iter().enumerate() {
        let (word, bit) = (at / 64, 1 << (at % 64));
        let places = places.entry(value).or_default();
        match places.last_mut() {
            Some((last, bits)) if *last == word => *bits |= bit,
            _ => places.push((word, bit)),
        }
    }
    let mut open = vec![u64::MAX; left.len().div_ceil(64)];
    for value in right {
        let Some(places) = places.get(value) else {
            continue;
        };
        let mut places = places.iter().peekable();
        let mut carry = false;
        for (word, open) in open.iter_mut().enumerate() {
            let places = places.next_if(|(at, _)| *at == word);
            let places = places.map_or(0, |(_, bits)| *bits);
            let (sum, one) = open.overflowing_add(*open & places);
            let (sum, other) = sum.overflowing_add(carry.into());
            carry = one || other;
            *open = sum | (*open & !places);
        }
    }
    open.iter().map(|open| open.count_zeros() as usize).sum()
}
