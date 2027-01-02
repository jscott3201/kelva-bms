//! The site model: typed tables, drafts, published revisions and the generated graph.
//!
//! So far there is the stream that all site configuration is published into, the way to its next revision, and the way of
//! that one into the running node:
//!
//! 1. [`section`]: the seven parts of the site configuration.
//! 2. [`record`] and [`value`]: what a section is made of, what stands in each field, and whether it is configured or
//!    operated.
//! 3. [`canonical`] and [`document`]: the one text of what each part of a section says, and the digests.
//! 4. [`revision`]: the numbered revisions, which nothing changes once they are published, and the
//!    [parts](revision::section_parts) that a section is cut into and stored in.
//! 5. [`rows`]: the same row by row, and what differs between the head and what somebody wants there.
//! 6. [`draft`]: the changes that somebody collects for the next one.
//! 7. [`check`] and [`plan`]: what would come of a draft, what is wrong with it, and what is published of it.
//! 8. [`load`]: how much of all this one plan has in memory, and how large a site configuration can be.
//! 9. [`publish`]: the one door for a plan and a publish, which asks every part of the node first.
//! 10. [`rollback`]: what takes published revisions back, as a draft like any other.
//! 11. [`apply`]: every part of the node is given what was published, and which one runs which revision.
//!
//! The tables `model_revision`, `model_revision_part` and `model_section_part` are of the record kind content revision,
//! `model_draft` with its `model_draft_change` is a ledger record, and [`model_applied`](apply::SHAPE) is a queue.
//!
//! The designs are the site model note, `docs/design/site-model.md` (AIO-9), and for the revisions the
//! configuration and identity note, `docs/design/configuration-identity.md` (AIO-17). Nothing here is a stable
//! surface before 1.0.

pub mod apply;
pub mod canonical;
pub mod check;
pub mod document;
pub mod draft;
mod journal;
pub mod load;
pub mod plan;
pub mod publish;
pub mod record;
pub mod revision;
pub mod rollback;
pub mod rows;
pub mod section;
pub mod value;

#[cfg(test)]
mod tests;
