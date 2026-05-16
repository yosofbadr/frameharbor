use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crossbeam_channel::{RecvTimeoutError, unbounded};
use serde::{Deserialize, Serialize};

use crate::cancel::CancelToken;
use crate::error::{Error, Result};
use crate::hash::{Buffer, hash_file};
use crate::job::JobId;
use crate::progress::{Countdown, Rate, fraction};
use crate::queue::Queue;
use crate::report::{CopyStatus, Report, ReportDestination};
use crate::source::{absolute, same_file};
use crate::store::{Store, manifests_in};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// What to verify.
#[derive(Debug, Clone)]
pub enum VerifyTarget {
    /// Every destination of one job.
    Job(JobId),
    /// Every report that a destination folder carries.
    Folder(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum VerifyEvent {
    Started {
        job_ids: Vec<JobId>,
        files: u64,
        bytes: u64,
    },
    Progress(VerifyProgress),
    Finished {
        result: VerifyResult,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VerifyProgress {
    pub fraction: f64,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub bytes_per_sec: Option<u64>,
    pub eta_secs: Option<u64>,
    pub current: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyResult {
    pub job_ids: Vec<JobId>,
    pub checked: u64,
    pub ok: u64,
    pub missing: Vec<FileRef>,
    /// Files whose content or size differs, or that can no longer be read.
    pub mismatched: Vec<FileRef>,
    /// Destinations that are not there, so none of their files were checked.
    pub unreachable: Vec<String>,
}

impl VerifyResult {
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.missing.is_empty() && self.mismatched.is_empty() && self.unreachable.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRef {
    pub destination: String,
    /// Relative to the destination.
    pub path: String,
}

/// Reads files that earlier ingests wrote and compares them with their reports.
pub fn verify(
    store: &Store,
    target: &VerifyTarget,
    cancel: &CancelToken,
    observer: &mut dyn FnMut(&VerifyEvent),
) -> Result<VerifyResult> {
    let mut checklist = Checklist::default();
    match target {
        VerifyTarget::Job(id) => {
            let report = store.report(id)?;
            for (index, destination) in report.summary.destinations.iter().enumerate() {
                checklist.add(&report, index, Path::new(&destination.path));
            }
            checklist.job_ids.push(id.clone());
        }
        VerifyTarget::Folder(folder) => {
            let folder = absolute(folder);
            for report in manifests_in(&folder) {
                if let Some(index) = destination_at(&report, &folder) {
                    checklist.add(&report, index, &folder);
                    checklist.job_ids.push(report.summary.job_id);
                }
            }
            if checklist.job_ids.is_empty() {
                return Err(Error::ReportNotFound(folder.display().to_string()));
            }
        }
    }
    let Checklist {
        job_ids,
        files,
        unreachable,
    } = checklist;
    let checks: Vec<Check> = files.into_values().collect();

    observer(&VerifyEvent::Started {
        job_ids: job_ids.clone(),
        files: checks.len() as u64,
        bytes: checks.iter().map(|check| check.bytes).sum(),
    });
    let verdicts = run(&checks, cancel, observer)?;

    let refs = |wanted: Verdict| -> Vec<FileRef> {
        verdicts
            .iter()
            .zip(&checks)
            .filter(|(verdict, _)| **verdict == wanted)
            .map(|(_, check)| FileRef {
                destination: check.destination.to_string_lossy().into_owned(),
                path: check.path.clone(),
            })
            .collect()
    };
    let (missing, mismatched) = (refs(Verdict::Missing), refs(Verdict::Mismatched));
    let result = VerifyResult {
        job_ids,
        checked: checks.len() as u64,
        ok: (checks.len() - missing.len() - mismatched.len()) as u64,
        missing,
        mismatched,
        unreachable,
    };
    observer(&VerifyEvent::Finished {
        result: result.clone(),
    });
    Ok(result)
}

/// The files to check, without duplicates: re-running an ingest lists the
/// files of the first run again as existing.
#[derive(Default)]
struct Checklist {
    job_ids: Vec<JobId>,
    files: BTreeMap<(PathBuf, String), Check>,
    unreachable: Vec<String>,
}

struct Check {
    destination: PathBuf,
    path: String,
    bytes: u64,
    hash: Option<String>,
}

impl Checklist {
    /// Adds what a report says about one of its destinations, now at `root`.
    fn add(&mut self, report: &Report, destination: usize, root: &Path) {
        if !root.is_dir() {
            self.unreachable.push(root.to_string_lossy().into_owned());
            return;
        }
        for file in &report.files {
            for copy in &file.copies {
                if copy.destination != destination || copy.status == CopyStatus::Failed {
                    continue;
                }
                let key = (root.to_owned(), copy.to.clone());
                // A hash says more than a size, and later reports know better.
                if file.hash.is_some() || !self.files.contains_key(&key) {
                    let check = Check {
                        destination: root.to_owned(),
                        path: copy.to.clone(),
                        bytes: file.bytes,
                        hash: file.hash.clone(),
                    };
                    self.files.insert(key, check);
                }
            }
        }
    }
}

/// Finds which destination of a report a folder is. The drive may have been
/// mounted under another name when the report was written.
fn destination_at(report: &Report, folder: &Path) -> Option<usize> {
    let destinations = &report.summary.destinations;
    let is_folder = |destination: &ReportDestination| {
        let path = Path::new(&destination.path);
        path == folder || same_file(path, folder)
    };
    let present = |index: usize| {
        report
            .files
            .iter()
            .flat_map(|file| &file.copies)
            .filter(|copy| copy.destination == index && folder.join(&copy.to).exists())
            .count()
    };
    destinations.iter().position(is_folder).or_else(|| {
        // `rev` because `max_by_key` prefers the last of equals.
        (0..destinations.len())
            .rev()
            .max_by_key(|&index| present(index))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Ok,
    Missing,
    Mismatched,
}

/// Checks all files, several at a time, and returns verdicts in their order.
fn run(
    checks: &[Check],
    cancel: &CancelToken,
    observer: &mut dyn FnMut(&VerifyEvent),
) -> Result<Vec<Verdict>> {
    let clock = Instant::now();
    let (mut rate, mut countdown) = (Rate::default(), Countdown::default());
    let bytes_total = checks.iter().map(|check| check.bytes).sum();
    let bytes_done = AtomicU64::new(0);
    let current = AtomicUsize::new(0);
    let mut verdicts = vec![Verdict::Ok; checks.len()];
    let mut files_done = 0;

    let mut progress = |files_done: u64| {
        let now = clock.elapsed();
        let done = bytes_done.load(Relaxed);
        rate.sample(now, done);
        let files_total = checks.len() as u64;
        let is_done = files_done == files_total;
        VerifyEvent::Progress(VerifyProgress {
            fraction: if bytes_total == 0 {
                fraction(files_done, files_total)
            } else {
                fraction(done, bytes_total)
            },
            files_done,
            files_total,
            bytes_done: done,
            bytes_total,
            bytes_per_sec: rate.get().map(|rate| rate as u64),
            eta_secs: countdown.update(now, bytes_total.saturating_sub(done), rate.get()),
            current: checks
                .get(current.load(Relaxed))
                .filter(|_| !is_done)
                .map(|check| check.path.clone()),
        })
    };

    let queues = Queue::by_size(checks.iter().map(|check| check.bytes).enumerate());
    std::thread::scope(|scope| {
        let (sender, results) = unbounded();
        for queue in &queues {
            for _ in 0..queue.shape.lanes {
                let (sender, bytes_done, current) = (sender.clone(), &bytes_done, &current);
                scope.spawn(move || {
                    let mut buffer = Buffer::new(queue.shape.block_bytes);
                    while let Some(index) = queue.take() {
                        current.store(index, Relaxed);
                        match checks[index].run(&mut buffer, cancel, bytes_done) {
                            Some(verdict) => {
                                let _ = sender.send((index, verdict));
                            }
                            None => break,
                        }
                    }
                });
            }
        }
        drop(sender);
        let mut next_progress = Instant::now();
        loop {
            match results.recv_deadline(next_progress) {
                Ok((index, verdict)) => {
                    verdicts[index] = verdict;
                    files_done += 1;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if Instant::now() >= next_progress {
                observer(&progress(files_done));
                next_progress = Instant::now() + PROGRESS_INTERVAL;
            }
        }
    });
    if files_done < checks.len() as u64 {
        return Err(Error::Cancelled);
    }
    observer(&progress(files_done));
    Ok(verdicts)
}

impl Check {
    /// `None` if cancelled. Always adds the full size to `bytes_done`.
    fn run(
        &self,
        buffer: &mut Buffer,
        cancel: &CancelToken,
        bytes_done: &AtomicU64,
    ) -> Option<Verdict> {
        if cancel.is_cancelled() {
            return None;
        }
        let mut read = 0;
        let verdict = match self.compare(buffer, |bytes| {
            read += bytes;
            bytes_done.fetch_add(bytes, Relaxed);
            !cancel.is_cancelled()
        }) {
            Ok(verdict) => verdict?,
            Err(error) if is_missing(&error) => Verdict::Missing,
            Err(_) => Verdict::Mismatched,
        };
        bytes_done.fetch_add(self.bytes.saturating_sub(read), Relaxed);
        Some(verdict)
    }

    fn compare(
        &self,
        buffer: &mut Buffer,
        on_read: impl FnMut(u64) -> bool,
    ) -> io::Result<Option<Verdict>> {
        let path = self.destination.join(&self.path);
        let metadata = fs::metadata(&path)?;
        if !metadata.is_file() || metadata.len() != self.bytes {
            return Ok(Some(Verdict::Mismatched));
        }
        let Some(expected) = &self.hash else {
            return Ok(Some(Verdict::Ok));
        };
        let found = hash_file(&path, buffer, on_read)?;
        Ok(found.map(|found| {
            if found.blake3.to_hex().as_str() == expected.as_str() {
                Verdict::Ok
            } else {
                Verdict::Mismatched
            }
        }))
    }
}

fn is_missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}
