use std::fs::File;
use std::io;
use std::path::Path;

use md5::Md5;
use sha1::Sha1;
use sha2::digest::DynDigest;
use sha2::{Digest, Sha512};
use xxhash_rust::xxh3::Xxh3;
use xxhash_rust::xxh64::Xxh64;

use crate::cancel::CancelToken;
use crate::disk::open_uncached;
use crate::hash::Buffer;

const BUFFER_BYTES: usize = 4 << 20;

/// The hash formats of ASC MHL, in the order the schema wants them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Format {
    C4,
    Md5,
    Sha1,
    Xxh128,
    Xxh3,
    Xxh64,
}

impl Format {
    const ALL: [(Self, &'static str); 6] = [
        (Self::C4, "c4"),
        (Self::Md5, "md5"),
        (Self::Sha1, "sha1"),
        (Self::Xxh128, "xxh128"),
        (Self::Xxh3, "xxh3"),
        (Self::Xxh64, "xxh64"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let mut formats = Self::ALL.into_iter();
        formats
            .find(|(_, own)| *own == name)
            .map(|(format, _)| format)
    }

    /// Hashes a file from disk. `None` if cancelled.
    pub fn hash_file(self, path: &Path, cancel: &CancelToken) -> io::Result<Option<String>> {
        let mut file: File = open_uncached(path)?;
        let mut buffer = Buffer::new(BUFFER_BYTES);
        let mut hasher = Hasher::new(self);
        while buffer.fill(&mut file)? > 0 {
            if cancel.is_cancelled() {
                return Ok(None);
            }
            hasher.update(buffer.filled());
        }
        Ok(Some(hasher.finish()))
    }
}

enum Hasher {
    Sha(Box<dyn DynDigest>),
    C4(Sha512),
    Xxh128(Box<Xxh3>),
    Xxh3(Box<Xxh3>),
    Xxh64(Xxh64),
}

impl Hasher {
    fn new(format: Format) -> Self {
        match format {
            Format::C4 => Self::C4(Sha512::new()),
            Format::Md5 => Self::Sha(Box::new(Md5::new())),
            Format::Sha1 => Self::Sha(Box::new(Sha1::new())),
            Format::Xxh128 => Self::Xxh128(Box::default()),
            Format::Xxh3 => Self::Xxh3(Box::default()),
            Format::Xxh64 => Self::Xxh64(Xxh64::new(0)),
        }
    }

    fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Sha(hasher) => hasher.update(bytes),
            Self::C4(hasher) => Digest::update(hasher, bytes),
            Self::Xxh128(hasher) | Self::Xxh3(hasher) => hasher.update(bytes),
            Self::Xxh64(hasher) => hasher.update(bytes),
        }
    }

    fn finish(self) -> String {
        match self {
            Self::Sha(hasher) => hex(&hasher.finalize()),
            Self::C4(hasher) => c4_text(&hasher.finalize()),
            Self::Xxh128(hasher) => format!("{:032x}", hasher.digest128()),
            Self::Xxh3(hasher) => format!("{:016x}", hasher.digest()),
            Self::Xxh64(hasher) => format!("{:016x}", hasher.digest()),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The C4 id of some bytes, which is how a chain file seals its manifests.
pub(super) fn c4(bytes: &[u8]) -> String {
    c4_text(&Sha512::digest(bytes))
}

/// Writes a SHA-512 digest as one big number in base 58, padded to 90
/// characters.
fn c4_text(digest: &[u8]) -> String {
    const ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    const DIGITS: usize = 88;
    let mut number = digest.to_vec();
    let mut text = vec![b'1'; DIGITS];
    for digit in text.iter_mut().rev() {
        let mut remainder = 0;
        for byte in &mut number {
            let value = remainder << 8 | u32::from(*byte);
            *byte = (value / 58) as u8;
            remainder = value % 58;
        }
        *digit = ALPHABET[remainder as usize];
    }
    let digits = text.into_iter().map(char::from);
    "c4".chars().chain(digits).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_digest_is_padded() {
        let mut digest = [0; 64];
        digest[63] = 58;
        assert_eq!(c4_text(&digest), format!("c4{}21", "1".repeat(86)));
    }

    /// The values come from the tests of the `ascmhl` reference tool.
    #[test]
    fn every_format_agrees_with_the_reference_tool() {
        const CONTENT: &str = "media-hash-list";
        const C4: &str = "c456LycWwpMMS7VDZEKvYv2L1uJS6s4qAFnaJdnQiy5JVbBFZMA8aLDS6SPaJjLqxXH4qZdnbuktopMt9frtC2qL1R";
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), CONTENT).unwrap();
        for (format, expected) in [
            (Format::C4, C4),
            (Format::Md5, "9db0fc9f30f5ee70041a7538809e2858"),
            (Format::Sha1, "7b57673ac5633937a55b59009ad0c57ee08188b7"),
            (Format::Xxh128, "61a67c014f703a456ee7a776fd8c06bd"),
            (Format::Xxh3, "6d4cbd75905c81aa"),
            (Format::Xxh64, "584b2ea1974f2b7c"),
        ] {
            let hash = format.hash_file(file.path(), &CancelToken::new()).unwrap();
            assert_eq!(hash.as_deref(), Some(expected), "{}", format.name());
            assert_eq!(Format::from_name(format.name()), Some(format));
        }
        assert_eq!(c4(CONTENT.as_bytes()), C4);
    }
}
