//! The kinds of entries: one closed list for each crate, with the type of the body of each.

use serde::Serialize;

use super::entry::is_kind;

/// What an entry of one kind says beside its envelope. [`journal_kinds!`](crate::journal_kinds) makes a type the body of
/// a kind.
///
/// Its fields and their words are read for as long as the journal is kept. The comments on them go into the schema of the
/// kind, so they are for whoever reads the journal and have no link.
pub trait Body: Serialize {
    /// The kind. No other type has it.
    const KIND: EntryKind;
}

/// What happened, as `<crate>.<thing>.<what happened>`: three words of lower-case letters, digits and `_`, such as
/// `points.claim.placed`. It stays for good.
///
/// Only the list of a crate makes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntryKind(&'static str);

impl EntryKind {
    /// For [`journal_kinds!`](crate::journal_kinds) alone: with it a kind is in the list of its crate and has a schema.
    /// The gate refuses another caller.
    #[doc(hidden)]
    #[must_use]
    pub const fn listed(name: &'static str) -> Self {
        assert!(is_kind(name), "a kind of a journal entry is three words");
        Self(name)
    }

    /// Its one spelling, in the store and everywhere else.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
}

/// Makes the one list of the kinds that a crate writes into the [journal](crate::journal), each with the type of its
/// [body](crate::journal::Body). A crate has it once, beside those types.
///
/// ```
/// # use kelva_base::journal::journal_kinds;
/// # use serde::{Serialize, Serializer};
/// # struct DraftOpened<'a>(&'a str);
/// # impl Serialize for DraftOpened<'_> {
/// #     fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
/// #         to.serialize_str(self.0)
/// #     }
/// # }
/// journal_kinds! {
///     DraftOpened<'_> = "model.draft.opened";
/// }
/// ```
///
/// A name that is not three words does not compile, also when nothing uses the kind:
///
/// ```compile_fail
/// # use kelva_base::journal::journal_kinds;
/// # use serde::{Serialize, Serializer};
/// # struct DraftOpened<'a>(&'a str);
/// # impl Serialize for DraftOpened<'_> {
/// #     fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
/// #         to.serialize_str(self.0)
/// #     }
/// # }
/// journal_kinds! {
///     DraftOpened<'_> = "model.draft";
/// }
/// ```
///
/// The list also makes a test of the crate, which holds the schema of each body against the one that is checked in. For
/// that the crate has `schemars` and the feature `journal-schemas` under `[dev-dependencies]`, and each type says
/// `#[cfg_attr(test, derive(schemars::JsonSchema))]`.
#[macro_export]
macro_rules! journal_kinds {
    ($($body:ty = $kind:literal;)+) => {
        // A constant of a trait is only looked at where something uses it.
        $(const _: $crate::journal::EntryKind = $crate::journal::EntryKind::listed($kind);)+

        $(impl $crate::journal::Body for $body {
            const KIND: $crate::journal::EntryKind = $crate::journal::EntryKind::listed($kind);
        })+

        #[cfg(test)]
        #[test]
        fn each_kind_of_an_entry_has_its_schema_checked_in() -> ::core::result::Result<(), ::std::string::String> {
            // Of what is written: a field that can be `null` is always there.
            let settings = ::schemars::generate::SchemaSettings::draft2020_12().for_serialize();
            let schemas = [$({
                let schemas = settings.clone().into_generator();
                ($kind, schemas.into_root_schema_for::<$body>().to_value())
            }),+];
            $crate::journal::schemas::hold(
                env!("CARGO_PKG_NAME"),
                env!("CARGO_MANIFEST_DIR"),
                schemas,
            )
        }
    };
}
