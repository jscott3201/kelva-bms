//! The classes of what a draft changes, worked out from its rows and from nothing else.

use std::fmt;

use kelva_base::digest::Digest;
use sha2::{Digest as _, Sha256};

use super::{Change, ChangeClass, Record};
use crate::rows::Fields;

impl ChangeClass {
    /// Every class, each at the place that it has as a number.
    pub const ALL: [Self; 7] = [
        Self::Label,
        Self::Additive,
        Self::ReadBehaviour,
        Self::BindingBasis,
        Self::Control,
        Self::Authority,
        Self::Reachability,
    ];

    /// Its one spelling in the store, the API and the exports.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Label => "label",
            Self::Additive => "additive",
            Self::ReadBehaviour => "read_behaviour",
            Self::BindingBasis => "binding_basis",
            Self::Control => "control",
            Self::Authority => "authority",
            Self::Reachability => "reachability",
        }
    }
}

/// The classes of the change of one row. One that goes away has one. A new one has its own and that of every field it has that
/// [counts there](super::Field::counts_on_a_new_row), an edited row that of every field that changes, and a row that stays as
/// it is has none.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Classes(u8);

impl Classes {
    /// Those of a row that is `before` in the head and is to be `after`.
    ///
    /// What nobody has declared, a record or a field, counts as [authority](ChangeClass::Authority): only a person
    /// decides about it. It can be in a head that an older node has published.
    pub(crate) fn of(
        record: Option<&Record>,
        before: Option<&Fields>,
        after: Option<&Fields>,
    ) -> Self {
        let mut classes = Self::default();
        let mut add = |change| {
            let class = record.and_then(|record| record.class_of(change).ok());
            classes.0 |= 1 << class.unwrap_or(ChangeClass::Authority) as u8;
        };
        match (before, after) {
            (None, None) => {}
            (None, Some(after)) => {
                add(Change::Added);
                let fields = record.map_or(&[][..], |record| record.fields);
                let counting = fields.iter().filter(|field| field.counts_on_a_new_row);
                let there = counting.filter(|field| after.contains_key(field.name));
                there.for_each(|field| add(Change::Edited(field.name)));
            }
            (Some(_), None) => add(Change::Removed),
            (Some(before), Some(after)) => {
                let names = before.keys().chain(after.keys());
                let edited = names.filter(|name| before.get(*name) != after.get(*name));
                edited.for_each(|name| add(Change::Edited(name)));
            }
        }
        classes
    }

    /// Whether the change has this class.
    #[must_use]
    pub const fn has(self, class: ChangeClass) -> bool {
        self.0 & (1 << class as u8) != 0
    }

    /// Each class that the change has, in the order of [`ChangeClass::ALL`].
    pub fn iter(self) -> impl Iterator<Item = ChangeClass> {
        ChangeClass::ALL
            .into_iter()
            .filter(move |class| self.has(*class))
    }
}

/// The codes of the classes.
impl fmt::Debug for Classes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set()
            .entries(self.iter().map(ChangeClass::code))
            .finish()
    }
}

/// The digest of the classes of each of these rows, in their order.
///
/// It is the SHA-256 of a JSON list in its [canonical](crate::canonical) form. Each row is in it as the list of its
/// classes' [codes](ChangeClass::code), in the order of [`ChangeClass::ALL`].
pub(crate) fn digest(rows: impl Iterator<Item = Classes>) -> Digest {
    let mut hash = Sha256::new();
    hash.update("[");
    for (at, row) in rows.enumerate() {
        let codes: Vec<_> = row.iter().map(|it| format!("\"{}\"", it.code())).collect();
        hash.update(if at == 0 { "[" } else { ",[" });
        hash.update(codes.join(","));
        hash.update("]");
    }
    hash.update("]");
    Digest::from_bytes(hash.finalize().into())
}

/// How many rows of a draft have each class. A row with two classes counts in both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassCounts([usize; ChangeClass::ALL.len()]);

impl ClassCounts {
    /// How many rows have this class.
    #[must_use]
    pub const fn of(&self, class: ChangeClass) -> usize {
        self.0[class as usize]
    }

    /// Each class that a row has, and how many have it, in the order of [`ChangeClass::ALL`].
    pub fn iter(&self) -> impl Iterator<Item = (ChangeClass, usize)> {
        let counts = ChangeClass::ALL
            .into_iter()
            .map(|class| (class, self.of(class)));
        counts.filter(|(_, count)| *count > 0)
    }
}

impl FromIterator<Classes> for ClassCounts {
    fn from_iter<T: IntoIterator<Item = Classes>>(rows: T) -> Self {
        let mut counts = Self::default();
        for class in rows.into_iter().flat_map(Classes::iter) {
            counts.0[class as usize] += 1;
        }
        counts
    }
}
