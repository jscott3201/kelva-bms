//! The digest that names content that never changes.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use sha2::{Digest as _, Sha256};

/// The SHA-256 of some bytes: two contents with the same digest are the same content.
///
/// It is stored as its 32 bytes and prints as 64 lower-case hexadecimal digits. The type does not say what the
/// bytes were, so a field of this type says it in its name.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest([u8; 32]);

impl Digest {
    /// The digest of `content`, byte for byte.
    #[must_use]
    pub fn of(content: &[u8]) -> Self {
        Self(Sha256::digest(content).into())
    }

    /// The digest with these bytes, for one that was stored. Any 32 bytes are a digest.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The bytes, to store.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// The digest's text, so that a log line or a failed test shows what a person can compare.
impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Reads the text that a digest prints as, and no other: upper case is refused, so a digest has one spelling.
impl FromStr for Digest {
    type Err = NotADigest;

    fn from_str(text: &str) -> Result<Self, NotADigest> {
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => Ok(byte - b'0'),
            b'a'..=b'f' => Ok(byte - b'a' + 10),
            _ => Err(NotADigest),
        };
        let digits: &[u8; 64] = text.as_bytes().try_into().map_err(|_| NotADigest)?;
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(digits.as_chunks::<2>().0) {
            *byte = digit(pair[0])? << 4 | digit(pair[1])?;
        }
        Ok(Self(bytes))
    }
}

/// A text is not 64 lower-case hexadecimal digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotADigest;

impl fmt::Display for NotADigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a digest is 64 hexadecimal digits in lower case")
    }
}

impl Error for NotADigest {}

#[cfg(test)]
mod tests {
    use super::*;

    /// The publisher of the algorithm gives these values: in FIPS 180-2, appendix B, for "abc" (one block, B.1), for
    /// 448 bits (two blocks, B.2) and for a million times "a" (15,626 blocks, B.3), and for the empty input in the
    /// test vectors of its validation program (SHA256ShortMsg, length 0). The publisher gives none for the bytes 0 to
    /// 255, whose blocks all differ from each other: that value is what `sha256sum` of GNU coreutils gives.
    #[test]
    fn a_digest_is_the_sha_256_of_the_bytes_and_prints_as_hex() {
        let million = vec![b'a'; 1_000_000];
        let counting: Vec<u8> = (0..=u8::MAX).collect();
        for (content, text) in [
            (
                &b""[..],
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            (
                b"abc",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
            (
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
                "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
            ),
            (
                &million,
                "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
            ),
            (
                &counting,
                "40aff2e9d2d8922e47afd4648e6967497158785fbd1da870e7110266bf944880",
            ),
        ] {
            let digest = Digest::of(content);
            assert_eq!(digest.to_string(), text);
            assert_eq!(format!("{digest:?}"), text);
            assert_eq!(Digest::from_bytes(*digest.as_bytes()), digest);
            assert_eq!(text.parse(), Ok(digest));
        }
        assert_ne!(Digest::of(b"abc"), Digest::of(b"abd"));
    }

    /// Lengths on both sides of where the padding takes another block, and of a full block. The values are what
    /// `sha256sum` of GNU coreutils gives for that many times "a". Each input starts at an odd address too, because
    /// the code of a processor may read the blocks where they are.
    #[test]
    fn the_digest_is_right_around_the_end_of_a_block_wherever_the_bytes_start() {
        #[repr(align(16))]
        struct Aligned([u8; 66]);
        let bytes = Aligned([b'a'; 66]);
        for (length, text) in [
            (
                55,
                "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
            ),
            (
                56,
                "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
            ),
            (
                63,
                "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34",
            ),
            (
                64,
                "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
            ),
            (
                65,
                "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0",
            ),
        ] {
            for start in [0, 1] {
                let digest = Digest::of(&bytes.0[start..start + length]);
                assert_eq!(digest.to_string(), text, "{length} bytes from {start}");
            }
        }
    }

    #[test]
    fn a_text_that_no_digest_prints_as_is_none() {
        let digest = Digest::of(b"abc").to_string();
        for text in [
            String::new(),
            digest.to_uppercase(),
            digest[1..].to_owned(),
            format!("{digest}0"),
            format!("g{}", &digest[1..]),
            format!("+{}", &digest[1..]),
            // As many bytes, and fewer characters.
            format!("\u{e9}{}", &digest[2..]),
        ] {
            assert_eq!(text.parse::<Digest>(), Err(NotADigest), "{text}");
        }
    }
}
