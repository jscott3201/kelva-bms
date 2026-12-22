//! A plan as text, for somebody who reads it. It has what people wrote, so it does not go into the log.
//!
//! What is in the way of it comes first. Then every row has a sign: `+` for a new one, `-` for one that goes, `~` for one
//! that changes and `=` for one that is as the draft wants it already. Under it is each field that changes, and in a row
//! that has moved also each that somebody else has changed. A value that is too long is [cut](compared) so that the
//! change can still be seen.

use std::fmt;

use super::compared::{alone, compared};
use super::{OtherDraft, OtherDrafts, Plan, PlannedField, PlannedRow};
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
            write!(f, "It cannot be published:\n{}", self.findings)?;
        }
        if self.changes_nothing() {
            f.write_str(
                "It changes nothing: the site configuration is already as the draft wants it.\n",
            )?;
        }
        for row in &self.rows {
            row.fmt(f)?;
        }
        if !self.not_checked.is_empty() {
            write!(f, "Not checked:\n{}", self.not_checked)?;
        }
        self.other_drafts.fmt(f)
    }
}

impl fmt::Display for PlannedRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = match (&self.before, &self.after) {
            (before, after) if before == after => '=',
            (None, _) => '+',
            (_, None) => '-',
            (Some(_), Some(_)) => '~',
        };
        write!(f, "{sign} {}", self.row)?;
        // The one that people know it by comes first.
        let mut rows = [&self.before, &self.after, &self.read]
            .into_iter()
            .flatten();
        let known_as = rows.find_map(|row| row.get("name").filter(|name| name.is_string()));
        match known_as {
            Some(known_as) => writeln!(f, ", {}", alone(known_as))?,
            None => f.write_str("\n")?,
        }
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

impl fmt::Display for OtherDrafts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.drafts.is_empty() {
            write!(f, "Also in other open drafts:\n{}", self.drafts)?;
        }
        if self.not_looked_through > 0 {
            let count = self.not_looked_through;
            writeln!(f, "Open drafts that were not looked through: {count}")?;
        }
        Ok(())
    }
}

impl fmt::Display for OtherDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}, ", self.draft)?;
        match &self.title {
            Some(title) => write!(f, "\"{}\"", visible(title))?,
            None => f.write_str("which is altered and cannot be read")?,
        }
        for row in self.rows.first() {
            write!(f, "\n    {row}")?;
        }
        match self.rows.more() {
            0 => Ok(()),
            more => write!(f, "\n    and {more} more"),
        }
    }
}
