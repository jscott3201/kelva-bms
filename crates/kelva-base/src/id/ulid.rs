//! The ULID inside an id: 48 bits of milliseconds since 1970, then 80 random bits.
//!
//! The `ulid` crate is not used because its parser also accepts upper case and drops the bits of
//! a value over 128 bits, and an id must have one spelling.

use std::fmt::{self, Write as _};
use std::time::{SystemTime, UNIX_EPOCH};

use super::TimeOutOfRange;

/// The length of a ULID's text, in bytes.
pub const LEN: usize = 26;

/// Crockford base 32 in lower case. It is in ASCII order, so texts sort as their values do.
pub const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

const TIME_BITS: u32 = 48;
const RANDOM_BITS: u32 = 80;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ulid(u128);

impl Ulid {
    pub fn new(at: SystemTime, random: [u8; 10]) -> Result<Self, TimeOutOfRange> {
        let millis = at
            .duration_since(UNIX_EPOCH)
            .map_err(|_| TimeOutOfRange)?
            .as_millis();
        if millis >> TIME_BITS != 0 {
            return Err(TimeOutOfRange);
        }
        let random = random
            .iter()
            .fold(0, |bits, &byte| bits << 8 | u128::from(byte));
        Ok(Self(millis << RANDOM_BITS | random))
    }

    /// Reads the canonical text. The error is the index of the first byte that cannot stand where
    /// it does.
    pub fn decode(text: &[u8; LEN]) -> Result<Self, usize> {
        let mut value = 0;
        for (at, byte) in text.iter().enumerate() {
            let digit = ALPHABET
                .iter()
                .position(|symbol| symbol == byte)
                .ok_or(at)?;
            // 26 digits hold 130 bits, so the first digit has room for three only.
            if at == 0 && digit > 7 {
                return Err(at);
            }
            value = value << 5 | digit as u128;
        }
        Ok(Self(value))
    }
}

impl fmt::Display for Ulid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for place in (0..LEN).rev() {
            let digit = (self.0 >> (5 * place)) as usize % ALPHABET.len();
            f.write_char(char::from(ALPHABET[digit]))?;
        }
        Ok(())
    }
}
