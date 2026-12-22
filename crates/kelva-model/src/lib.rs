//! The site model: typed tables, drafts, published revisions and the generated graph.
//!
//! So far there is the stream that all site configuration is published into:
//!
//! 1. [`section`]: the seven parts of the site configuration.
//! 2. [`record`]: what a section is made of, and whether a field is configured or operated.
//! 3. [`canonical`] and [`document`]: the one text of what a section says, and its digest.
//! 4. [`revision`]: the numbered revisions, which nothing changes once they are published.
//!
//! The tables are of the record kind content revision: `model_revision` and `model_section_document`.
//!
//! The designs are the site model note, `docs/design/site-model.md` (AIO-9), and for the revisions the
//! configuration and identity note, `docs/design/configuration-identity.md` (AIO-17). Nothing here is a stable
//! surface before 1.0.

pub mod canonical;
pub mod document;
pub mod record;
pub mod revision;
pub mod section;

#[cfg(test)]
mod declared;
