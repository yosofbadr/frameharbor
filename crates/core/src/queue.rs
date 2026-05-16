use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// From this size on, a file can keep a drive busy on its own. Below it, most
/// of the time goes into waiting for the file system.
const LARGE_FILE_BYTES: u64 = 16 << 20;

// Both shapes were the fastest or close to it for one and for two destinations
// on an internal SSD. The `bench` example measures them.
const LARGE: Shape = Shape {
    lanes: 1,
    blocks: 3,
    block_bytes: 8 << 20,
};
const SMALL: Shape = Shape {
    lanes: 8,
    blocks: 3,
    block_bytes: 2 << 20,
};

/// How to work through files of one size class.
#[derive(Clone, Copy)]
pub(crate) struct Shape {
    /// Files in progress at once.
    pub lanes: usize,
    /// Buffers per lane, which bounds how far a reader gets ahead of a writer.
    pub blocks: usize,
    pub block_bytes: usize,
}

/// Files of similar size, handed out to the lanes that work on them.
pub(crate) struct Queue {
    pub shape: Shape,
    files: Vec<usize>,
    next: AtomicUsize,
}

impl Queue {
    /// Sorts files, given as index and size, into a large and a small queue.
    pub fn by_size(files: impl Iterator<Item = (usize, u64)>) -> [Self; 2] {
        let (large, small): (Vec<_>, Vec<_>) =
            files.partition(|&(_, bytes)| bytes >= LARGE_FILE_BYTES);
        [(LARGE, large), (SMALL, small)].map(|(shape, files)| Self {
            shape: Shape {
                lanes: shape.lanes.min(files.len()),
                ..shape
            },
            files: files.into_iter().map(|(index, _)| index).collect(),
            next: AtomicUsize::new(0),
        })
    }

    pub fn take(&self) -> Option<usize> {
        self.files.get(self.next.fetch_add(1, Relaxed)).copied()
    }
}
