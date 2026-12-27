//! What the tables of the runtime have in common: a row is written whole, with a digest of what it says, and whoever reads
//! it holds it against that.

use kelva_base::digest::Digest;
use kelva_base::store::{Shape, StoreError};
use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{Params, Transaction, params_from_iter};
use sha2::{Digest as _, Sha256};

/// One of the tables.
pub(super) struct Table {
    pub(super) shape: Shape,
    /// Its columns, in the order of the values of a row.
    pub(super) columns: &'static [&'static str],
    /// The most bytes that the node writes into one value.
    pub(super) longest: usize,
}

impl Table {
    /// Adds a row. Nothing here changes one that is there.
    pub(super) fn insert(
        &self,
        change: &Transaction<'_>,
        row: impl IntoIterator<Item = Sql>,
    ) -> Result<(), StoreError> {
        let places = vec!["?"; self.columns.len()].join(", ");
        let (name, columns) = (self.shape.name, self.columns.join(", "));
        let insert = format!("INSERT INTO {name} ({columns}) VALUES ({places})");
        let inserted = change.execute(&insert, params_from_iter(row));
        inserted.map_err(|error| self.shape.why(change, error))?;
        Ok(())
    }

    /// The first `most` of the rows that `which` names: it is the end of the query, from `WHERE` on.
    pub(super) fn rows(
        &self,
        moment: &Transaction<'_>,
        which: &str,
        values: impl Params,
        most: usize,
    ) -> Result<Vec<Vec<Sql>>, StoreError> {
        let mut rows = Vec::new();
        self.each(moment, &format!("{which} LIMIT {most}"), values, |row| {
            rows.push(row);
            Ok::<_, StoreError>(())
        })?;
        Ok(rows)
    }

    /// Hands out each of the rows that `which` names, one after the other, until `takes` has an error.
    ///
    /// Anybody may have written into the file. So a value that is longer than the node writes it is not even read, and
    /// comes out as no bytes. A text that is none comes out as its bytes. No digest is the right one for either.
    pub(super) fn each<E: From<StoreError>>(
        &self,
        moment: &Transaction<'_>,
        which: &str,
        values: impl Params,
        mut takes: impl FnMut(Vec<Sql>) -> Result<(), E>,
    ) -> Result<(), E> {
        let columns = self.columns.iter().map(|column| {
            let longest = self.longest;
            format!("CASE WHEN octet_length({column}) > {longest} THEN x'' ELSE {column} END")
        });
        let columns = columns.collect::<Vec<_>>().join(", ");
        let query = format!("SELECT {columns} FROM {} {which}", self.shape.name);
        let why = |error| self.shape.why(moment, error);
        let mut query = moment.prepare(&query).map_err(why)?;
        let mut rows = query.query(values).map_err(why)?;
        while let Some(row) = rows.next().map_err(why)? {
            let value = |at| {
                Ok(match row.get_ref(at)? {
                    ValueRef::Text(text) => match str::from_utf8(text) {
                        Ok(text) => Sql::Text(text.to_owned()),
                        Err(_) => Sql::Blob(text.to_owned()),
                    },
                    ValueRef::Null => Sql::Null,
                    ValueRef::Integer(number) => Sql::Integer(number),
                    ValueRef::Real(number) => Sql::Real(number),
                    ValueRef::Blob(bytes) => Sql::Blob(bytes.to_owned()),
                })
            };
            let row = (0..self.columns.len()).map(value).collect::<Result<_, _>>();
            takes(row.map_err(why)?)?;
        }
        Ok(())
    }

    /// The digest of these values of a row of this table, and of whatever belongs to it. Two with the same one are the same,
    /// to the last bit of a number.
    pub(super) fn digest<'a>(&self, values: impl IntoIterator<Item = &'a Sql>) -> Digest {
        digest_over(self.shape.name, values)
    }

    /// The values of a row with their digest after them, as [`opened`](Self::opened) takes them.
    pub(super) fn sealed<const N: usize>(&self, row: [Sql; N]) -> impl Iterator<Item = Sql> {
        let digest = self.digest(&row);
        row.into_iter().chain([blob(&digest)])
    }

    /// The values of a row before their digest, and what is behind that. `None` when somebody has altered one of them, or
    /// the disk has.
    pub(super) fn opened<const N: usize>(&self, mut row: Vec<Sql>) -> Option<([Sql; N], Vec<Sql>)> {
        let mut rest = row.split_off(N.min(row.len()));
        let is_whole = rest.first() == Some(&blob(&self.digest(&row)));
        let content = rest.split_off(1.min(rest.len()));
        let values = <[Sql; N]>::try_from(row).ok()?;
        is_whole.then_some((values, content))
    }
}

/// The digest of these values, which are a `what`. Each goes in with its kind and its length, so no two lists of values are
/// the same bytes, and nor are the same values of another `what`.
pub(super) fn digest_over<'a>(what: &str, values: impl IntoIterator<Item = &'a Sql>) -> Digest {
    let mut hash = Sha256::new();
    let mut add = |kind: u8, bytes: &[u8]| {
        hash.update([kind]);
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    add(0, what.as_bytes());
    for value in values {
        match value {
            Sql::Null => add(1, &[]),
            Sql::Integer(number) => add(2, &number.to_le_bytes()),
            // To the last bit, so `-0.0` is another value than `0.0`. A site revision has no `-0.0`: what comes from one has `0.0`.
            Sql::Real(number) => add(3, &number.to_bits().to_le_bytes()),
            Sql::Text(text) => add(4, text.as_bytes()),
            Sql::Blob(bytes) => add(5, bytes),
        }
    }
    Digest::from_bytes(hash.finalize().into())
}

pub(super) fn blob(digest: &Digest) -> Sql {
    Sql::Blob(digest.as_bytes().to_vec())
}

/// The digest in a column. `None` when there is none.
pub(super) fn digest_in(value: &Sql) -> Option<Digest> {
    match value {
        Sql::Blob(bytes) => Some(Digest::from_bytes(bytes.as_slice().try_into().ok()?)),
        _ => None,
    }
}

/// The whole number in a column. `None` when there is none.
pub(super) const fn integer(value: &Sql) -> Option<i64> {
    match value {
        Sql::Integer(number) => Some(*number),
        _ => None,
    }
}

/// The text in a column. `None` when there is none.
pub(super) fn text_in(value: &Sql) -> Option<&str> {
    match value {
        Sql::Text(text) => Some(text),
        _ => None,
    }
}
