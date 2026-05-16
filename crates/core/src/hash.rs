use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use blake3::Hash;
use xxhash_rust::xxh64::Xxh64;

use crate::disk::open_uncached;

/// Uncached I/O goes straight to the drive only from page-aligned memory.
const PAGE: usize = 16 * 1024;

/// From this size on, BLAKE3 gains from spreading one buffer over all cores.
const PARALLEL_HASH_BYTES: usize = 256 * 1024;

/// A reusable, page-aligned block of memory.
#[derive(Default)]
pub(crate) struct Buffer {
    memory: Vec<u8>,
    start: usize,
    capacity: usize,
    filled: usize,
}

impl Buffer {
    pub fn new(capacity: usize) -> Self {
        let memory = vec![0; capacity + PAGE];
        let start = memory.as_ptr().align_offset(PAGE);
        Self {
            memory,
            start,
            capacity,
            filled: 0,
        }
    }

    pub fn filled(&self) -> &[u8] {
        &self.memory[self.start..self.start + self.filled]
    }

    /// Reads until the buffer is full or the file ends, so every write but a
    /// file's last one stays aligned. Returns the number of bytes read.
    pub fn fill(&mut self, file: &mut File) -> io::Result<usize> {
        self.filled = 0;
        while self.filled < self.capacity {
            let free = self.start + self.filled..self.start + self.capacity;
            match file.read(&mut self.memory[free]) {
                Ok(0) => break,
                Ok(count) => self.filled += count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(self.filled)
    }
}

/// Two hashes of the same bytes: BLAKE3, which proves a copy, and xxh64, which
/// other ASC MHL tools can check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Digests {
    pub blake3: Hash,
    pub xxh64: u64,
}

impl Digests {
    /// The canonical form: big-endian, in lower case hex.
    #[must_use]
    pub fn xxh64_hex(&self) -> String {
        format!("{:016x}", self.xxh64)
    }
}

pub(crate) struct Hasher {
    blake3: blake3::Hasher,
    xxh64: Xxh64,
}

impl Hasher {
    pub fn new() -> Self {
        Self {
            blake3: blake3::Hasher::new(),
            xxh64: Xxh64::new(0),
        }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        if bytes.len() >= PARALLEL_HASH_BYTES {
            self.blake3.update_rayon(bytes);
        } else {
            self.blake3.update(bytes);
        }
        self.xxh64.update(bytes);
    }

    pub fn finish(&self) -> Digests {
        Digests {
            blake3: self.blake3.finalize(),
            xxh64: self.xxh64.digest(),
        }
    }
}

/// Hashes a file from disk. `on_read` hears about each block and returns
/// `false` to stop early, which gives `None`.
pub(crate) fn hash_file(
    path: &Path,
    buffer: &mut Buffer,
    mut on_read: impl FnMut(u64) -> bool,
) -> io::Result<Option<Digests>> {
    let mut file = open_uncached(path)?;
    let mut hasher = Hasher::new();
    loop {
        let count = buffer.fill(&mut file)?;
        if !on_read(count as u64) {
            return Ok(None);
        }
        if count == 0 {
            return Ok(Some(hasher.finish()));
        }
        hasher.update(buffer.filled());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashing_in_blocks_equals_hashing_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("file");
        let content: Vec<u8> = (0..1_000_003_u32).map(|i| ((i * 31) >> 3) as u8).collect();
        std::fs::write(&path, &content).unwrap();
        for capacity in [PAGE, 300 * 1024, 2 << 20] {
            let digests = hash_file(&path, &mut Buffer::new(capacity), |_| true).unwrap();
            let expected = Digests {
                blake3: blake3::hash(&content),
                xxh64: xxhash_rust::xxh64::xxh64(&content, 0),
            };
            assert_eq!(digests, Some(expected), "{capacity}");
        }
        let stopped = hash_file(&path, &mut Buffer::new(PAGE), |_| false).unwrap();
        assert_eq!(stopped, None);
    }

    #[test]
    fn xxh64_is_written_in_its_canonical_form() {
        // The values that `xxhsum -H64` prints. The second starts with a zero.
        for (content, hex) in [("", "ef46db3751d8e999"), ("clip 8", "042bfefcfdf4da88")] {
            let mut hasher = Hasher::new();
            hasher.update(content.as_bytes());
            assert_eq!(hasher.finish().xxh64_hex(), hex);
        }
    }

    #[test]
    fn buffers_are_page_aligned() {
        let buffer = Buffer::new(PAGE);
        assert_eq!(buffer.memory[buffer.start..].as_ptr().align_offset(PAGE), 0);
    }
}
