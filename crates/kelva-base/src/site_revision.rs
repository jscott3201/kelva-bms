//! How a record names the site configuration that it relied on.

use crate::digest::Digest;

/// One section of one site revision: the number of the revision, and the digest of the section that the record
/// relied on.
///
/// A record keeps both. The number says when in the site's history it was. The digest says what the section held,
/// and it stays the same through every revision that does not touch the section. So a binding that was decided
/// against the `model` section still stands on the same ground after a revision that only changed a grant.
///
/// Which section it is follows from the field that holds this, such as the model section for a binding. Nothing
/// cites a revision of the site model: there is only the site's one stream of revisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SiteRevisionRef {
    /// The number of the site revision. The first one is 1.
    pub revision: u64,
    /// The digest of the section relied on, as that revision has it.
    pub section_digest: Digest,
}
