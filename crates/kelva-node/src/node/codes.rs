//! The words of an enum in the journal.

/// Gives an enum its `code`, the one word of each variant, and for tests `ALL`, which has every variant. Both come from
/// one list, and it does not compile without a variant that the enum has.
macro_rules! codes {
    ($(#[$doc:meta])+ $of:ident { $($variant:ident => $word:expr,)+ }) => {
        impl $of {
            /// Every one.
            #[cfg(test)]
            pub const ALL: [Self; [$($word),+].len()] = [$(Self::$variant),+];

            $(#[$doc])+
            #[must_use]
            pub const fn code(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }
        }
    };
}

pub(super) use codes;
