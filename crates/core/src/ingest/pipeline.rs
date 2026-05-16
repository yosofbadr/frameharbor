//! The threads that move the bytes.
//!
//! A lane is one reader and one writer per destination. The reader reads each
//! source file once and hands every block to its writers while it hashes the
//! block itself. A finished file goes to its destination's verifiers, which
//! read it back from disk, compare hashes and rename it into place.
//!
//! Large files share one lane, since each of them can keep a drive busy alone.
//! Small files spend most of their time waiting for the file system, so
//! several lanes work on them at once.

use std::fs::{self, File, FileTimes};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::thread::Scope;

use crossbeam_channel::{Receiver, Sender, unbounded};

use super::destination::{Destination, Partial};
use super::{IngestOptions, Step};
use crate::cancel::CancelToken;
use crate::disk::{identity, open_uncached, sync};
use crate::error::describe;
use crate::hash::{Buffer, Digests, Hasher, hash_file};
use crate::plan::{Plan, PlannedFile};
use crate::queue::{Queue, Shape};
use crate::report::{CopyStatus, ReportCopy};
use crate::store::Store;

pub(super) enum Update {
    Hashed { file: usize, digests: Digests },
    Settled { file: usize, copy: ReportCopy },
}

pub(super) struct Pipeline<'a> {
    files: &'a [PlannedFile],
    source: &'a Path,
    source_identity: Option<(u64, u64)>,
    destinations: Vec<Destination<'a>>,
    options: &'a IngestOptions,
    cancel: &'a CancelToken,
    queues: [Queue; 2],
    counters: Counters,
    failure: OnceLock<String>,
}

/// Bytes over all destinations. A failed copy counts in full, so that both
/// numbers end at the size of the job.
pub(super) struct Counters {
    copied: AtomicU64,
    verified: AtomicU64,
    active_writers: AtomicUsize,
    current: AtomicUsize,
}

impl Counters {
    pub fn copied(&self) -> u64 {
        self.copied.load(Relaxed)
    }

    pub fn verified(&self) -> u64 {
        self.verified.load(Relaxed)
    }

    pub fn copying(&self) -> bool {
        self.active_writers.load(Relaxed) > 0
    }

    /// The file most recently started.
    pub fn current(&self) -> Option<usize> {
        let index = self.current.load(Relaxed);
        (index != usize::MAX).then_some(index)
    }
}

impl<'a> Pipeline<'a> {
    pub fn new(
        store: &'a Store,
        plan: &'a Plan,
        options: &'a IngestOptions,
        cancel: &'a CancelToken,
    ) -> Self {
        let to_copy = plan
            .files
            .iter()
            .enumerate()
            .filter(|(_, planned)| planned.copies.iter().any(|copy| !copy.existing))
            .map(|(index, planned)| (index, planned.file.bytes));
        let queues = Queue::by_size(to_copy);
        let lanes: usize = queues.iter().map(|queue| queue.shape.lanes).sum();
        Self {
            files: &plan.files,
            source: plan.source.root(),
            source_identity: identity(plan.source.root()).ok(),
            destinations: plan
                .destinations
                .iter()
                .map(|destination| {
                    Destination::new(Path::new(&destination.path), store, &options.job_id)
                })
                .collect(),
            options,
            cancel,
            queues,
            counters: Counters {
                copied: AtomicU64::new(0),
                verified: AtomicU64::new(0),
                active_writers: AtomicUsize::new(lanes * plan.destinations.len()),
                current: AtomicUsize::new(usize::MAX),
            },
            failure: OnceLock::new(),
        }
    }

    pub fn counters(&self) -> &Counters {
        &self.counters
    }

    /// Why copying ended early, if the source went away.
    pub fn failure(&self) -> Option<String> {
        self.failure.get().cloned()
    }

    pub fn sync_folders(&self) -> io::Result<()> {
        self.destinations
            .iter()
            .try_for_each(Destination::sync_folders)
    }

    /// Starts all threads. They are done when `updates` disconnects.
    pub fn start<'scope>(&'scope self, scope: &'scope Scope<'scope, '_>, updates: &Sender<Update>) {
        for queue in &self.queues {
            let to_verifiers: Vec<Sender<Written>> = (0..self.destinations.len())
                .map(|destination| {
                    let (sender, written) = unbounded();
                    for _ in 0..queue.shape.lanes {
                        let end = self.end(destination, updates);
                        let written = written.clone();
                        scope.spawn(move || end.verify_all(&written, queue.shape.block_bytes));
                    }
                    sender
                })
                .collect();
            for _ in 0..queue.shape.lanes {
                let writers = to_verifiers
                    .iter()
                    .enumerate()
                    .map(|(destination, to_verifiers)| {
                        let (sender, messages) = unbounded();
                        let end = self.end(destination, updates);
                        let to_verifiers = to_verifiers.clone();
                        scope.spawn(move || {
                            end.write_all(&messages, &to_verifiers);
                            self.counters.active_writers.fetch_sub(1, Relaxed);
                        });
                        sender
                    })
                    .collect();
                let updates = updates.clone();
                scope.spawn(move || self.read_all(queue, writers, &updates));
            }
        }
    }

    fn end(&self, index: usize, updates: &Sender<Update>) -> DestinationEnd<'_> {
        DestinationEnd {
            pipeline: self,
            index,
            updates: updates.clone(),
        }
    }

    fn probe(&self, step: Step<'_>) {
        if let Some(probe) = &self.options.probe {
            probe(step);
        }
    }

    fn read_all(&self, queue: &Queue, writers: Vec<Sender<Message>>, updates: &Sender<Update>) {
        let mut lane = Lane {
            pipeline: self,
            writers,
            blocks: BlockPool::new(queue.shape),
        };
        while !self.cancel.is_cancelled()
            && self.failure.get().is_none()
            && let Some(index) = queue.take()
        {
            self.counters.current.store(index, Relaxed);
            let copy = Arc::new(FileCopy {
                index,
                live: AtomicUsize::new(0),
            });
            match lane.read(&copy) {
                Ok(Some(digests)) => {
                    let _ = updates.send(Update::Hashed {
                        file: index,
                        digests,
                    });
                    lane.send(index, || Message::Finish(digests));
                }
                Ok(None) => {}
                Err(reason) => {
                    lane.send(index, || Message::Fail(reason.clone()));
                    self.check_source();
                }
            }
        }
    }

    pub fn source_is_there(&self) -> bool {
        identity(self.source).ok() == self.source_identity
    }

    /// Tells a file that cannot be read from a card that was pulled out.
    fn check_source(&self) {
        if !self.source_is_there() {
            let _ = self
                .failure
                .set("The source is no longer available.".to_owned());
        }
    }
}

/// One source file on its way to its destinations.
struct FileCopy {
    index: usize,
    /// Writers that have not failed.
    live: AtomicUsize,
}

enum Message {
    Start(Arc<FileCopy>),
    Block(Arc<Block>),
    /// The file was read to its end and did not change.
    Finish(Digests),
    Fail(String),
}

struct Lane<'a> {
    pipeline: &'a Pipeline<'a>,
    /// One per destination.
    writers: Vec<Sender<Message>>,
    blocks: BlockPool,
}

impl Lane<'_> {
    /// Sends a message to every writer that takes part in copying a file.
    fn send(&self, file: usize, message: impl Fn() -> Message) {
        let copies = &self.pipeline.files[file].copies;
        for (writer, copy) in self.writers.iter().zip(copies) {
            if !copy.existing {
                let _ = writer.send(message());
            }
        }
    }

    /// Streams one file to its writers. `None` if there was no point in
    /// reading on, because of a cancellation or because every writer failed.
    fn read(&mut self, copy: &Arc<FileCopy>) -> Result<Option<Digests>, String> {
        let pipeline = self.pipeline;
        let planned = &pipeline.files[copy.index];
        let writers = planned.copies.iter().filter(|copy| !copy.existing).count();
        copy.live.store(writers, Relaxed);
        self.send(copy.index, || Message::Start(Arc::clone(copy)));

        let path = pipeline.source.join(&planned.file.path);
        let mut file = open_uncached(&path).map_err(|error| io_message(&error))?;
        let mut hasher = Hasher::new();
        let mut read = 0;
        loop {
            let mut block = self.blocks.take();
            let count = block
                .buffer
                .fill(&mut file)
                .map_err(|error| io_message(&error))? as u64;
            pipeline.probe(Step::Read { source: &path });
            if pipeline.cancel.is_cancelled() || copy.live.load(Relaxed) == 0 {
                return Ok(None);
            }
            read += count;
            if count == 0 || read > planned.file.bytes {
                break;
            }
            let block = Arc::new(block);
            self.send(copy.index, || Message::Block(Arc::clone(&block)));
            hasher.update(block.buffer.filled());
        }

        let digests = hasher.finish();
        let metadata = fs::metadata(&path).map_err(|error| io_message(&error))?;
        let unchanged = read == planned.file.bytes
            && metadata.len() == planned.file.bytes
            && metadata.modified().ok() == Some(planned.file.modified)
            && planned.digests.is_none_or(|expected| expected == digests);
        if unchanged {
            Ok(Some(digests))
        } else {
            Err("Source file changed while it was being copied.".to_owned())
        }
    }
}

/// A fixed set of buffers that go round between a reader and its writers.
struct BlockPool {
    free: Receiver<Buffer>,
    give_back: Sender<Buffer>,
}

struct Block {
    buffer: Buffer,
    give_back: Sender<Buffer>,
}

impl BlockPool {
    fn new(shape: Shape) -> Self {
        let (give_back, free) = unbounded();
        for _ in 0..shape.blocks {
            let _ = give_back.send(Buffer::new(shape.block_bytes));
        }
        Self { free, give_back }
    }

    /// Waits until a writer is done with a block if all are in use.
    fn take(&self) -> Block {
        Block {
            buffer: self.free.recv().expect("the pool holds a sender itself"),
            give_back: self.give_back.clone(),
        }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        let _ = self.give_back.send(std::mem::take(&mut self.buffer));
    }
}

/// A temporary file that is complete but not yet proven.
struct Written {
    index: usize,
    digests: Digests,
    partial: Partial,
}

/// The side of the pipeline that belongs to one destination.
struct DestinationEnd<'a> {
    pipeline: &'a Pipeline<'a>,
    index: usize,
    updates: Sender<Update>,
}

/// A file a writer is in the middle of.
struct Writing {
    copy: Arc<FileCopy>,
    file: File,
    partial: Partial,
    written: u64,
}

impl DestinationEnd<'_> {
    fn destination(&self) -> &Destination<'_> {
        &self.pipeline.destinations[self.index]
    }

    fn write_all(&self, messages: &Receiver<Message>, to_verifiers: &Sender<Written>) {
        // Empty between files, and after a failure until the next file starts.
        let mut writing: Option<Writing> = None;
        for message in messages {
            match message {
                Message::Start(copy) => writing = self.start(copy),
                Message::Block(block) => {
                    if let Some(mut current) = writing.take() {
                        let bytes = block.buffer.filled();
                        match current.file.write_all(bytes) {
                            Ok(()) => {
                                current.written += bytes.len() as u64;
                                self.count_copied(bytes.len() as u64);
                                writing = Some(current);
                            }
                            Err(error) => self.give_up(&current, io_message(&error)),
                        }
                    }
                }
                Message::Finish(digests) => {
                    if let Some(current) = writing.take() {
                        match self.finish(&current) {
                            Ok(()) => {
                                let _ = to_verifiers.send(Written {
                                    index: current.copy.index,
                                    digests,
                                    partial: current.partial,
                                });
                            }
                            Err(error) => self.give_up(&current, io_message(&error)),
                        }
                    }
                }
                Message::Fail(reason) => {
                    if let Some(current) = writing.take() {
                        self.give_up(&current, reason);
                    }
                }
            }
        }
    }

    fn start(&self, copy: Arc<FileCopy>) -> Option<Writing> {
        let to = &self.pipeline.files[copy.index].copies[self.index].to;
        match self.destination().create_partial(to) {
            Ok((file, partial)) => Some(Writing {
                copy,
                file,
                partial,
                written: 0,
            }),
            Err(error) => {
                copy.live.fetch_sub(1, Relaxed);
                self.count_copied(self.bytes(copy.index));
                self.fail(copy.index, 0, io_message(&error));
                None
            }
        }
    }

    fn finish(&self, writing: &Writing) -> io::Result<()> {
        let modified = self.pipeline.files[writing.copy.index].file.modified;
        writing
            .file
            .set_times(FileTimes::new().set_modified(modified))?;
        sync(&writing.file)
    }

    fn give_up(&self, writing: &Writing, reason: String) {
        let index = writing.copy.index;
        writing.copy.live.fetch_sub(1, Relaxed);
        self.count_copied(self.bytes(index) - writing.written);
        self.fail(index, 0, reason);
    }

    fn verify_all(&self, written: &Receiver<Written>, block_bytes: usize) {
        let mut buffer = Buffer::new(block_bytes);
        for Written {
            index,
            digests,
            partial,
        } in written
        {
            let counters = &self.pipeline.counters;
            if !counters.copying() {
                counters.current.store(index, Relaxed);
            }
            self.pipeline.probe(Step::Written {
                partial: partial.path(),
            });
            let mut checked = 0;
            let found = hash_file(partial.path(), &mut buffer, |bytes| {
                checked += bytes;
                counters.verified.fetch_add(bytes, Relaxed);
                !self.pipeline.cancel.is_cancelled()
            });
            match found {
                Ok(None) => {}
                Ok(Some(found)) if found == digests => {
                    self.pipeline.probe(Step::Verified {
                        partial: partial.path(),
                    });
                    self.place(index, partial);
                }
                Ok(Some(_)) => {
                    self.fail(index, checked, "Copy does not match the source.".to_owned());
                }
                Err(error) => self.fail(index, checked, io_message(&error)),
            }
        }
    }

    fn place(&self, index: usize, partial: Partial) {
        let planned = &self.pipeline.files[index];
        let to = &planned.copies[self.index].to;
        match self.destination().place(partial, to, planned.file.name()) {
            Ok(to) => self.settle(index, to, CopyStatus::Verified, None),
            Err(error) => self.fail(index, planned.file.bytes, io_message(&error)),
        }
    }

    fn bytes(&self, file: usize) -> u64 {
        self.pipeline.files[file].file.bytes
    }

    fn count_copied(&self, bytes: u64) {
        self.pipeline.counters.copied.fetch_add(bytes, Relaxed);
    }

    fn fail(&self, file: usize, verified: u64, reason: String) {
        let missed = self.bytes(file).saturating_sub(verified);
        self.pipeline.counters.verified.fetch_add(missed, Relaxed);
        let to = self.pipeline.files[file].copies[self.index].to.clone();
        self.settle(file, to, CopyStatus::Failed, Some(reason));
    }

    fn settle(&self, file: usize, to: String, status: CopyStatus, error: Option<String>) {
        let copy = ReportCopy {
            destination: self.index,
            to,
            status,
            error,
        };
        let _ = self.updates.send(Update::Settled { file, copy });
    }
}

fn io_message(error: &io::Error) -> String {
    format!("{}.", describe(error))
}
