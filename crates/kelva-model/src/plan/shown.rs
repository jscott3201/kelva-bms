//! A plan as text, for somebody who reads it. It has what people wrote, so it does not go into the log.
//!
//! What is in the way of it comes first. Then every row says what becomes of it, with a sign: `+` for a new one, `-` for
//! one that is removed, `~` for one that changes and `=` for one that is as the draft wants it already. Under it is each
//! field that changes, and in a row that has moved also each that somebody else has changed. A value that is too long is
//! [cut](compared) so that the change can still be seen.
//!
//! Only a value has a bound. The text of a whole plan has none of its own: that of the largest draft that was tried has
//! 142 MB. So whoever sends one writes it out as it comes, and does not make one text of it first.

use std::fmt;

use super::compared::{alone, compared};
use super::{Finding, OtherDraft, Plan, PlannedField, PlannedRow};
use crate::rows::RowId;
use crate::value::{name, visible};

impl fmt::Display for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let draft = self.token.draft;
        write!(f, "{}, revision {}, on ", draft.id, draft.revision)?;
        match &self.token.head {
            Some(head) => write!(f, "the site revision {}", head.revision)?,
            None => f.write_str("a site without a revision")?,
        }
        writeln!(f, ": \"{}\"", visible(&self.title))?;
        if !self.findings.is_empty() {
            let findings = self.findings.map(|it| match it {
                Finding::Row(it) => it.shown(&self.known_as(&it.place.row)),
                Finding::BeingFilled { .. } => it.to_string(),
            });
            write!(f, "It cannot be published:\n{findings}")?;
        }
        // Of a draft that is not whole nobody knows what it wants.
        let is_a_part = matches!(self.findings.first(), [Finding::BeingFilled { .. }, ..]);
        if self.changes_nothing() && !is_a_part {
            f.write_str(
                "It changes nothing: the site configuration is already as the draft wants it.\n",
            )?;
        }
        for row in &self.rows {
            row.fmt(f)?;
        }
        if !self.not_checked.is_empty() {
            let places = self.not_checked.map(|it| it.shown(&self.known_as(&it.row)));
            write!(f, "Not checked:\n{places}")?;
        }
        let others = &self.other_drafts;
        if !others.drafts.is_empty() {
            let drafts = others.drafts.map(|it| self.shared_with(it));
            write!(f, "Also in other open drafts:\n{drafts}")?;
        }
        match others.not_looked_through {
            0 => Ok(()),
            count => writeln!(f, "Open drafts that were not looked through: {count}"),
        }
    }
}

impl Plan {
    /// What stands behind a row for the name that people know it by. It is empty when the plan does not have the row.
    fn known_as(&self, row: &RowId) -> String {
        let found = self.rows.binary_search_by(|it| it.row.cmp(row));
        found.map_or_else(|_| String::new(), |at| self.rows[at].known_as())
    }

    /// Another draft, with the rows that both change.
    fn shared_with(&self, other: &OtherDraft) -> String {
        let mut shown = match &other.title {
            Some(title) => format!("{}, \"{}\"", other.draft, visible(title)),
            None => format!("{}, which is altered and cannot be read", other.draft),
        };
        for row in other.rows.first() {
            shown += &format!("\n    {row}{}", self.known_as(row));
        }
        match other.rows.more() {
            0 => shown,
            more => format!("{shown}\n    and {more} more"),
        }
    }
}

impl PlannedRow {
    /// The name that the head has, or what comes nearest to that.
    fn known_as(&self) -> String {
        let rows = [&self.before, &self.after, &self.read]
            .into_iter()
            .flatten();
        let mut names = rows.filter_map(|row| row.get("name").filter(|name| name.is_string()));
        names
            .next()
            .map_or_else(String::new, |name| format!(", {}", alone(name)))
    }
}

impl fmt::Display for PlannedRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (becomes, is_right) = match (&self.before, &self.after) {
            (before, after) if before == after => ("=", " is already as the draft wants it"),
            (None, _) => ("+ new", ""),
            (_, None) => ("- removed", ""),
            (Some(_), Some(_)) => ("~ changed", ""),
        };
        writeln!(f, "{becomes} {}{}{is_right}", self.row, self.known_as())?;
        if self.has_moved() {
            f.write_str("    Somebody has changed this row since it was read ")?;
            match self.read_in {
                Some(revision) => writeln!(f, "in the site revision {revision}:")?,
                None => f.write_str("on a site without a revision:\n")?,
            }
        }
        for field in self.fields() {
            let PlannedField {
                name: field,
                read,
                before,
                after,
            } = field;
            let (field, drafted) = (name(field), compared(before, after));
            write!(f, "    {field}: ")?;
            if self.has_moved() {
                let moved = compared(read, before);
                write!(f, "was {}, is {}{}", moved.left, moved.right, moved.change)?;
                // Where the draft differs from the head is not always where the head differs from what was read.
                if moved.right != drafted.left {
                    write!(f, "\n    {field}: is {}", drafted.left)?;
                }
            } else {
                f.write_str(&drafted.left)?;
            }
            writeln!(f, " -> {}{}", drafted.right, drafted.change)?;
        }
        Ok(())
    }
}
