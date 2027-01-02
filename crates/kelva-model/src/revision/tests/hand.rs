//! Somebody who writes to the tables without the node.

use super::*;

/// Somebody with another program for the store, who knows how the node works its digests out. It is done here in another
/// way than the node does it, with SQL and plain JSON, so each holds the other.
pub(crate) struct Hand(Connection);

impl Hand {
    pub(crate) fn of(folder: &Folder) -> Self {
        let other = Connection::open(folder.file()).unwrap();
        let unchecked = "PRAGMA ignore_check_constraints = ON";
        other.execute_batch(unchecked).unwrap();
        Self(other)
    }

    pub(crate) fn does(&self, sql: &str) {
        self.0.execute_batch(sql).unwrap();
    }

    /// Does it without the indexes of the changed parts whose names end like this. They stay as they are.
    pub(crate) fn does_beside(&self, indexes: &str, sql: &str) {
        let index = format!("FROM sqlite_schema WHERE name LIKE 'model_revision_part_{indexes}'");
        self.does(&format!(
            "CREATE TEMP TABLE was AS SELECT * {index};
             PRAGMA writable_schema = ON; DELETE {index}; PRAGMA writable_schema = RESET;
             {sql};
             PRAGMA writable_schema = ON; INSERT INTO sqlite_schema SELECT * FROM was; PRAGMA writable_schema = RESET;"
        ));
    }

    fn text(&self, sql: &str, of: impl rusqlite::Params) -> String {
        self.0.query_row(sql, of, |row| row.get(0)).unwrap()
    }

    /// Says that the revision has made this text of the part, or has emptied it, in place of what it says there.
    pub(crate) fn names(&self, revision: u64, section: &str, part: &str, text: Option<&str>) {
        let digest = text.map(|text| *Digest::of(text.as_bytes()).as_bytes());
        let puts = "INSERT OR IGNORE INTO model_section_part VALUES (?, ?)";
        // Nothing for one that is emptied.
        self.0.execute(puts, (digest, text)).unwrap();
        let row = (revision as i64, section, part, digest);
        let puts = "INSERT OR REPLACE INTO model_revision_part VALUES (?, ?, ?, ?)";
        self.0.execute(puts, row).unwrap();
    }

    /// Works every digest of the revision out again from the rows that there are now.
    pub(crate) fn fits(&self, revision: u64) {
        let number = revision as i64;
        let digest = |text: &str| Digest::of(text.as_bytes());
        let list = "\
SELECT coalesce('{' || group_concat('\"' || part || '\":\"' || lower(hex(digest)) || '\"', ',' ORDER BY part) || '}', '{}')
FROM (SELECT part, digest, max(revision) FROM model_revision_part WHERE section = ? AND revision <= ? GROUP BY part)
WHERE digest IS NOT NULL";
        let of_sections = Section::ALL.map(|section| {
            let list = self.text(list, (section.name(), number));
            (section.name(), digest(&list).to_string())
        });
        let sections = json!(BTreeMap::from(of_sections)).to_string();
        let rows =
            "SELECT section, part, lower(hex(digest)) FROM model_revision_part WHERE revision = ?";
        let mut rows = self.0.prepare(rows).unwrap();
        let rows = rows.query_map([number], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
        });
        let mut changed = BTreeMap::<String, BTreeMap<String, Option<String>>>::new();
        for (section, part, digest) in rows.unwrap().map(Result::unwrap) {
            // `hex` makes an empty text of no digest.
            let digest = Some(digest).filter(|it| !it.is_empty());
            changed.entry(section).or_default().insert(part, digest);
        }
        let changed = json!(changed).to_string();
        let sets = "UPDATE model_revision SET sections = ?, digest = ?, changed_parts = ? WHERE number = ?";
        let [of_list, of_changed] = [digest(&sections), digest(&changed)];
        let row = (&sections, of_list.as_bytes(), of_changed.as_bytes(), number);
        assert_eq!(self.0.execute(sets, row), Ok(1));
        self.record_fits(revision);
    }

    /// Works only the digest of its record out again.
    pub(crate) fn record_fits(&self, revision: u64) {
        let columns = "SELECT json_array(number, published_utc_us, publisher, summary, node_version, pins, \
             sections, lower(hex(digest)), lower(hex(changed_parts))) FROM model_revision WHERE number = ?";
        let digest = Digest::of(self.text(columns, [revision as i64]).as_bytes());
        let set = "UPDATE model_revision SET record_digest = ? WHERE number = ?";
        let row = (digest.as_bytes(), revision as i64);
        assert_eq!(self.0.execute(set, row), Ok(1));
    }
}
