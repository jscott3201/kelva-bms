//! What may never be in a line of the log, an error or a panic: a secret, and what is personal.
//!
//! [`Secret`] is for a password, a token, a key or a session cookie. [`Personal`] is for a person's name, email
//! address or telephone number, and for the network address that they sign in from. The address of a device and
//! the node's own are neither: an operator needs them to find a fault.
//!
//! Each prints one marker, the same for whatever it holds: no length, no beginning and no digest of it. So a type
//! that holds one can derive `Debug`. Neither can be serialized, borrowed or turned into what it holds. Whoever
//! needs the value makes the one call for it, [`Personal::reveal_personal`] or [`Secret::reveal_secret`], and
//! `scripts/check-raw-values.py` has the list of the files that may, with the reason of each.
//!
//! A type of another crate that has such a value inside gives it out in its wrapper, or by a call with the same
//! name. Under any other name the check would not find those who use it.
//!
//! Nothing here protects a value before it is wrapped, so wrap it where it comes in.

use std::fmt;

/// Something about a person that the log, an error and a panic may not show. It prints as `[personal]`.
///
/// Two can be compared, and that takes longer the more they have in common. So it is not for a [`Secret`].
#[derive(Clone, PartialEq, Eq)]
pub struct Personal<T>(T);

impl<T> Personal<T> {
    /// Wraps `value`.
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// The value itself, for a row or an answer that is to have it. Never for the log, an error, a panic, or what a
    /// command prints: when a service runs it, that is in the system journal.
    ///
    /// Only the files that `scripts/check-raw-values.py` lists may call it.
    pub const fn reveal_personal(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Personal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl<T> fmt::Display for Personal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[personal]")
    }
}

/// Something that opens a door to whoever knows it. It prints as `[secret]`.
///
/// It cannot be copied or compared. Whoever needs to compare one adds a comparison here that takes as long for every
/// value. The memory that it was in is not cleared when it is dropped.
pub struct Secret<T>(T);

impl<T> Secret<T> {
    /// Wraps `value`.
    pub const fn new(value: T) -> Self {
        Self(value)
    }

    /// The value itself, for the one step that needs it. Nothing may show it to anybody.
    ///
    /// Only the files that `scripts/check-raw-values.py` lists may call it.
    pub const fn reveal_secret(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl<T> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[secret]")
    }
}

#[cfg(test)]
mod tests;
