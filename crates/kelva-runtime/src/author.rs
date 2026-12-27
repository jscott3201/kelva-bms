//! Who decided something about what runs.

use kelva_base::digest::Digest;
use kelva_base::id::PersonId;
use kelva_base::journal::Name;

/// Who chose a point for an input, let the input [pass a device's fault](crate::binding::DeviceFault::Pass), or saved a
/// [binding](crate::record::binding). Its debug form does not show the name of a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Author {
    /// A person.
    Person {
        /// Which one.
        id: PersonId,
        /// What they were called then.
        name: Name,
    },
    /// The settings file of the node, by the digest of its bytes. Nobody knows here who wrote it.
    NodeFile(Digest),
}
