//! What this crate writes into the [journal](kelva_base::journal): the two ends of the life of a draft, and its
//! publication. What is between them is in the rows of the draft.

use std::collections::BTreeMap;

use kelva_base::journal::journal_kinds;
use serde::Serialize;

journal_kinds! {
    DraftOpened<'_> = "model.draft.opened";
    DraftDiscarded = "model.draft.discarded";
    RevisionPublished<'_> = "model.revision.published";
}

/// Somebody opened a draft of a change of the site configuration. The entry is about the draft.
#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(crate) struct DraftOpened<'a> {
    /// The site revisions that it reverses, when it was opened as a rollback. An ordinary draft does not have this at all.
    /// It says how the draft began: somebody may have edited it since.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "Reverses"))]
    pub(crate) reverses: Option<Reverses>,
    /// What it is called, in one line of whoever opened it.
    pub(crate) title: &'a str,
}

/// Site revisions in a row.
#[derive(Clone, Copy, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(crate) struct Reverses {
    /// The number of the first of them.
    pub(crate) first: u64,
    /// The number of the last one. It is the same when there is only one.
    pub(crate) last: u64,
}

/// Somebody gave a draft up. It takes no change any more. The entry is about the draft.
#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(crate) struct DraftDiscarded {
    /// The revision that the draft had.
    pub(crate) revision: u64,
}

/// A draft became a site revision. The entry is about the draft.
#[derive(Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(crate) struct RevisionPublished<'a> {
    /// The digest of the changes in the draft.
    pub(crate) changes: String,
    /// How many rows it changes of each class that a row of it has, by the code of the class. A row with two classes
    /// counts in both.
    #[cfg_attr(test, schemars(extend("propertyNames" = { "enum": crate::record::ChangeClass::ALL.map(crate::record::ChangeClass::code) })))]
    pub(crate) classes: BTreeMap<&'static str, usize>,
    /// The digest of the site revision.
    pub(crate) digest: String,
    /// The revision of the draft that was published.
    pub(crate) draft_revision: u64,
    /// The digest of the node's settings file, when that file has made the site revision. That of anybody else does not have
    /// this at all.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "String"))]
    pub(crate) node_file: Option<String>,
    /// The parts of the node that have said that they can take the change. It is null when none ran that could be asked.
    pub(crate) prepared: Option<&'a [&'static str]>,
    /// The number of the site revision.
    pub(crate) site_revision: u64,
}
