mod board;
mod destination;
mod pipeline;

use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{RecvTimeoutError, unbounded};
use serde::{Deserialize, Serialize};

use crate::cancel::CancelToken;
use crate::disk::Volume;
use crate::error::{Error, IoContext, Result, describe};
use crate::job::JobId;
use crate::mhl::{self, HashedCopy};
use crate::plan::{Plan, PlanOptions, plan};
use crate::report::{CopyStatus, Outcome, Report, ReportSummary};
use crate::scan::{MediaFile, list};
use crate::source::{Source, absolute};
use crate::store::{RunningJob, Store, save_manifest};
use crate::time::LocalTime;

use board::Board;
use pipeline::Pipeline;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
const STATUS_INTERVAL: Duration = Duration::from_millis(250);

/// Options for running an ingest, on top of those for planning it.
#[derive(Clone)]
pub struct IngestOptions {
    pub job_id: JobId,
    /// Eject the source volume if every file verifies.
    pub eject: bool,
    /// Write ASC MHL manifests to every destination.
    pub mhl: bool,
    /// Lets tests act at exact points of a copy.
    #[doc(hidden)]
    pub probe: Option<Probe>,
}

impl Default for IngestOptions {
    fn default() -> Self {
        Self {
            job_id: JobId::generate(),
            eject: false,
            mhl: true,
            probe: None,
        }
    }
}

#[doc(hidden)]
pub type Probe = Arc<dyn Fn(Step<'_>) + Send + Sync>;

#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub enum Step<'a> {
    /// A block of the source file was read.
    Read { source: &'a Path },
    /// A temporary file is complete and on disk, but not yet read back.
    Written { partial: &'a Path },
    /// A temporary file passed verification and is about to be renamed.
    Verified { partial: &'a Path },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum IngestEvent {
    Started {
        job_id: JobId,
        source: Source,
        destinations: Vec<String>,
        layout: String,
        files: u64,
        bytes: u64,
    },
    Progress(Progress),
    /// Every copy of one source file is settled. Comes a second time, as
    /// failed, if the file turns out to have changed on the source since.
    File {
        path: String,
        status: CopyStatus,
        error: Option<String>,
    },
    Finished {
        report: Box<ReportSummary>,
    },
}

/// How far an ingest has come. Byte counts are source bytes: with several
/// destinations, `bytes_copied` is the average over them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub phase: Phase,
    pub fraction: f64,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_copied: u64,
    pub bytes_verified: u64,
    pub bytes_total: u64,
    pub bytes_per_sec: Option<u64>,
    pub eta_secs: Option<u64>,
    pub current: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Copying,
    Verifying,
    Finishing,
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::Copying => "copying",
            Self::Verifying => "verifying",
            Self::Finishing => "finishing",
        })
    }
}

/// Copies a source to every destination, verifies each copy and records the
/// result.
///
/// `observer` runs on the calling thread and does not hold up the copying.
/// An error means that nothing was copied and no report exists. Once copying
/// has started, every way it can end is an [`Outcome`] in the report.
pub fn ingest(
    store: &Store,
    source: &Path,
    plan_options: &PlanOptions,
    options: &IngestOptions,
    cancel: &CancelToken,
    observer: &mut dyn FnMut(&IngestEvent),
) -> Result<Report> {
    let started_at = LocalTime::now();
    let clock = Instant::now();
    let destinations = plan_options
        .destinations
        .iter()
        .map(|path| absolute(path).to_string_lossy().into_owned())
        .collect();
    let source = Source::inspect(source)?;
    let mut running = store.start_job(options.job_id.clone(), source, destinations)?;

    let plan = plan(running.job.source.root(), plan_options, cancel)?;
    plan.ensure_ready()?;
    for destination in &plan.destinations {
        create_destination(Path::new(&destination.path))?;
    }

    running.job.source = plan.source.clone();
    let total = plan.total();
    observer(&IngestEvent::Started {
        job_id: options.job_id.clone(),
        source: plan.source.clone(),
        destinations: running.job.destinations.clone(),
        layout: plan.layout.to_string(),
        files: total.files,
        bytes: total.bytes,
    });

    let mut board = Board::new(&plan, clock);
    let pipeline = Pipeline::new(store, &plan, options, cancel);
    run(&pipeline, &mut board, &mut running, observer);
    let synced = pipeline.sync_folders();

    let progress = board.finishing();
    running.update(progress.clone());
    observer(&IngestEvent::Progress(progress));

    let (added_files, unchecked) = if board.is_settled() && pipeline.failure().is_none() {
        match list_again(&pipeline, plan.source.root()) {
            Ok(found) => {
                for event in board.recheck(&found) {
                    observer(&event);
                }
                (Some(count_added(&found, &plan, plan_options)), None)
            }
            Err(error) => (None, Some(error)),
        }
    } else {
        (None, None)
    };

    let mut report = board.report(
        &options.job_id,
        started_at,
        pipeline.failure(),
        cancel.is_cancelled(),
    );
    if let Err(error) = synced {
        report.distrust(format!("Could not finish writing: {}.", describe(&error)));
    }
    report.summary.added_files = added_files;
    if let Some(error) = unchecked {
        report.distrust(format!(
            "Could not check the source for changes. {error}{}",
            if error.to_string().ends_with('.') {
                ""
            } else {
                "."
            }
        ));
    }
    if options.mhl {
        write_histories(store, &plan, &mut report, cancel);
    }
    save(store, &mut report)?;
    if options.eject && report.summary.outcome == Outcome::Verified && eject(&plan) {
        report.summary.ejected = true;
        save(store, &mut report)?;
    }
    drop(running);
    observer(&IngestEvent::Finished {
        report: Box::new(report.summary.clone()),
    });
    Ok(report)
}

fn create_destination(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
        Err(error) if !path.is_dir() => {
            Err(error).context(|| format!("Cannot create {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Runs the pipeline until all its threads are done and reports on the way.
fn run(
    pipeline: &Pipeline<'_>,
    board: &mut Board<'_>,
    running: &mut RunningJob,
    observer: &mut dyn FnMut(&IngestEvent),
) {
    for event in board.settle_existing() {
        observer(&event);
    }
    let (sender, updates) = unbounded();
    std::thread::scope(|scope| {
        pipeline.start(scope, &sender);
        drop(sender);
        let (mut next_progress, mut next_status) = (Instant::now(), Instant::now());
        loop {
            match updates.recv_deadline(next_progress) {
                Ok(update) => {
                    if let Some(event) = board.apply(update) {
                        observer(&event);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let now = Instant::now();
            if now >= next_progress {
                let progress = board.progress(pipeline.counters());
                if now >= next_status {
                    running.update(progress.clone());
                    next_status = now + STATUS_INTERVAL;
                }
                observer(&IngestEvent::Progress(progress));
                next_progress = now + PROGRESS_INTERVAL;
            }
        }
    });
    board.progress(pipeline.counters());
}

/// The files on the source once everything is copied. An unmounted volume can
/// leave an empty folder behind, which must not pass for an empty card.
fn list_again(pipeline: &Pipeline<'_>, source: &Path) -> Result<Vec<MediaFile>> {
    if pipeline.source_is_there() {
        list(source)
    } else {
        Err(Error::SourceNotFound(source.to_owned()))
    }
}

fn count_added(found: &[MediaFile], plan: &Plan, options: &PlanOptions) -> u64 {
    let planned: HashSet<&str> = plan
        .files
        .iter()
        .map(|planned| planned.file.path.as_str())
        .collect();
    let wanted = |file: &&MediaFile| {
        let only = options.only.as_ref();
        only.is_none_or(|kinds| kinds.contains(&file.kind))
    };
    found
        .iter()
        .filter(wanted)
        .filter(|file| !planned.contains(file.path.as_str()))
        .count() as u64
}

/// Adds what this job copied or read again to the ASC MHL history of every
/// destination.
///
/// The copies are verified with or without it, so a history that cannot be
/// written is noted in the report and does not change the outcome.
fn write_histories(store: &Store, plan: &Plan, report: &mut Report, cancel: &CancelToken) {
    let lock = store.lock_histories();
    for (index, destination) in report.summary.destinations.iter_mut().enumerate() {
        let files: Vec<HashedCopy> = report
            .files
            .iter()
            .zip(&plan.files)
            .filter_map(|(file, planned)| {
                let copy = file.copies.iter().find(|copy| copy.destination == index)?;
                let was_read = match copy.status {
                    CopyStatus::Verified => true,
                    // Its hashes are known in advance only if existing files
                    // are rehashed.
                    CopyStatus::Existing => planned.digests.is_some(),
                    CopyStatus::Failed => false,
                };
                Some(HashedCopy {
                    to: copy.to.clone(),
                    bytes: file.bytes,
                    xxh64: file.xxh64.clone().filter(|_| was_read)?,
                })
            })
            .collect();
        if files.is_empty() {
            continue;
        }
        if let Err(error) = &lock {
            destination.mhl_error =
                Some(format!("Cannot lock the histories: {}.", describe(error)));
            continue;
        }
        let recorded = mhl::record(
            Path::new(&destination.path),
            &plan.job_folder,
            files,
            &report.summary.started_at,
            cancel,
        );
        destination.mhl = recorded.manifests;
        destination.mhl_error = recorded.error;
    }
}

/// Writes the report to every destination and then to the data folder.
///
/// A destination that cannot take its report cannot be trusted with the files
/// either, so that turns a verified job into an incomplete one.
fn save(store: &Store, report: &mut Report) -> Result<()> {
    for index in 0..report.summary.destinations.len() {
        let destination = report.summary.destinations[index].path.clone();
        if let Err(error) = save_manifest(Path::new(&destination), report) {
            report.distrust(format!(
                "Could not save the report to {destination}: {}.",
                describe(&error)
            ));
        }
    }
    store.save_report(report)
}

/// Ejects the volume the source is on, unless a destination is on it too.
fn eject(plan: &Plan) -> bool {
    let volume_of = |path: &str| Volume::containing(Path::new(path)).ok();
    let Some(volume) = volume_of(&plan.source.path).filter(|volume| volume.name().is_some()) else {
        return false;
    };
    let shared = plan
        .destinations
        .iter()
        .filter_map(|destination| volume_of(&destination.path))
        .any(|other| other.mount_point == volume.mount_point);
    !shared
        && Command::new("/usr/sbin/diskutil")
            .arg("eject")
            .arg(&volume.mount_point)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
}
