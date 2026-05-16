use std::env;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process;

use rustix::fs::{FlockOperation, flock};
use rustix::process::{Pid, Signal, kill_process};
use serde::{Deserialize, Serialize};

use crate::disk::{replace_file, replace_file_durably};
use crate::error::{Error, IoContext, Result};
use crate::ingest::Progress;
use crate::job::{Job, JobId, JobList};
use crate::layout::Layout;
use crate::report::{Report, ReportList, ReportSummary};
use crate::source::{Source, same_file};
use crate::time::LocalTime;

/// The folder at the root of a destination that holds its reports.
pub const MANIFEST_FOLDER: &str = ".frameharbor";

/// User defaults, with every field present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub destinations: Vec<String>,
    pub layout: String,
    pub eject: bool,
    /// Write ASC MHL manifests.
    pub mhl: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            destinations: Vec::new(),
            layout: Layout::default().to_string(),
            eject: false,
            mhl: true,
        }
    }
}

/// FrameHarbor's data folder: config, reports and running jobs.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Uses `$FRAMEHARBOR_HOME`, or the user's Application Support folder.
    pub fn from_env() -> Result<Self> {
        let set = |name| env::var_os(name).filter(|value| !value.is_empty());
        let root = set("FRAMEHARBOR_HOME").map(PathBuf::from).or_else(|| {
            let home = PathBuf::from(set("HOME")?);
            Some(home.join("Library/Application Support/FrameHarbor"))
        });
        root.map(Self::at).ok_or_else(|| Error::Io {
            action: "Cannot find the data folder".to_owned(),
            source: io::Error::other("HOME is not set"),
        })
    }

    #[must_use]
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn config_path(&self) -> PathBuf {
        self.root.join("config.json")
    }

    /// The saved config with defaults filled in and the layout as a template.
    pub fn config(&self) -> Result<Config> {
        let path = self.config_path();
        let invalid = |reason: String| Error::InvalidConfig {
            path: path.clone(),
            reason,
        };
        let mut config: Config = match fs::read(&path) {
            Ok(bytes) => {
                serde_json::from_slice(&bytes).map_err(|error| invalid(error.to_string()))?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Config::default(),
            Err(error) => return Err(invalid(error.to_string())),
        };
        config.layout = Layout::resolve(&config.layout)
            .map_err(|error| invalid(error.to_string()))?
            .to_string();
        Ok(config)
    }

    pub fn save_config(&self, config: &Config) -> Result<()> {
        replace_file(&self.config_path(), &to_json(config)).context(|| "Cannot save config".into())
    }

    /// Saves the report in the data folder, where `history` finds it.
    pub fn save_report(&self, report: &Report) -> Result<()> {
        replace_file_durably(&self.report_path(&report.summary.job_id), &to_json(report))
            .context(|| "Cannot save the report".into())
    }

    pub fn report(&self, id: &JobId) -> Result<Report> {
        match fs::read(self.report_path(id)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(io::Error::from)
                .context(|| format!("Cannot read report {id}")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(Error::ReportNotFound(id.to_string()))
            }
            Err(error) => Err(error).context(|| format!("Cannot read report {id}")),
        }
    }

    /// Report summaries, newest first. Files that do not parse are left out.
    #[must_use]
    pub fn history(&self, limit: Option<usize>) -> ReportList {
        let mut ids = self.report_ids();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        let reports = ids
            .iter()
            .filter_map(|id| read_json::<ReportSummary>(&self.report_path(id)))
            .take(limit.unwrap_or(usize::MAX))
            .collect();
        ReportList { reports }
    }

    pub(crate) fn report_ids(&self) -> Vec<JobId> {
        ids_in(&self.root.join("reports"))
    }

    #[must_use]
    pub fn has_report(&self, id: &JobId) -> bool {
        self.report_path(id).exists()
    }

    pub(crate) fn report_path(&self, id: &JobId) -> PathBuf {
        self.root.join("reports").join(format!("{id}.json"))
    }

    fn jobs_folder(&self) -> PathBuf {
        self.root.join("jobs")
    }

    fn job_path(&self, id: &JobId) -> PathBuf {
        self.jobs_folder().join(format!("{id}.json"))
    }

    fn job_lock_path(&self, id: &JobId) -> PathBuf {
        self.jobs_folder().join(format!("{id}.lock"))
    }

    /// Jobs whose process is alive. Clears up after jobs that crashed.
    pub fn running_jobs(&self) -> Result<JobList> {
        if !self.jobs_folder().exists() {
            return Ok(JobList { jobs: Vec::new() });
        }
        let _registry = self.lock_registry()?;
        Ok(self.live_jobs())
    }

    /// Asks a running job to stop, the way Ctrl-C would.
    pub fn cancel_job(&self, id: &JobId) -> Result<()> {
        let jobs = self.running_jobs()?.jobs;
        jobs.iter()
            .find(|job| job.job_id == *id)
            .and_then(|job| i32::try_from(job.pid).ok())
            .and_then(Pid::from_raw)
            .and_then(|pid| kill_process(pid, Signal::INT).ok())
            .ok_or_else(|| Error::JobNotFound(id.to_string()))
    }

    /// Fails with [`Error::SourceBusy`] if an ingest from this source is running.
    pub fn ensure_idle(&self, source: &Source) -> Result<()> {
        ensure_idle(&self.running_jobs()?, source)
    }

    /// Registers this process as the one ingest running from `source`.
    pub(crate) fn start_job(
        &self,
        id: JobId,
        source: Source,
        destinations: Vec<String>,
    ) -> Result<RunningJob> {
        fs::create_dir_all(self.jobs_folder())
            .context(|| "Cannot create the data folder".into())?;
        let _registry = self.lock_registry()?;
        ensure_idle(&self.live_jobs(), &source)?;
        let lock_path = self.job_lock_path(&id);
        let register = || {
            let lock = File::create(&lock_path)?;
            flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
            io::Result::Ok(lock)
        };
        let running = RunningJob {
            path: self.job_path(&id),
            _lock: register().context(|| "Cannot register the job".into())?,
            lock_path,
            job: Job {
                job_id: id,
                pid: process::id(),
                started_at: LocalTime::now(),
                source,
                destinations,
                progress: Progress::default(),
            },
        };
        running
            .save()
            .context(|| "Cannot register the job".into())?;
        Ok(running)
    }

    /// Serialises starting and listing jobs across processes, so two ingests
    /// cannot both conclude that a source is free.
    fn lock_registry(&self) -> Result<File> {
        lock(&self.jobs_folder().join(".registry")).context(|| "Cannot lock the job list".into())
    }

    /// Serialises writing ASC MHL histories. Two jobs that end together must
    /// not both add the same generation.
    pub(crate) fn lock_histories(&self) -> io::Result<File> {
        lock(&self.root.join(".histories"))
    }

    /// A job is alive for as long as its process holds the lock on its lock
    /// file. Unlike a process id, that cannot be mistaken for another process.
    fn live_jobs(&self) -> JobList {
        let mut ids = ids_in(&self.jobs_folder());
        ids.sort_unstable();
        let jobs = ids
            .into_iter()
            .filter_map(|id| {
                let lock_path = self.job_lock_path(&id);
                let alive = File::open(&lock_path)
                    .is_ok_and(|lock| flock(&lock, FlockOperation::NonBlockingLockShared).is_err());
                if alive {
                    return read_json(&self.job_path(&id));
                }
                let _ = fs::remove_file(self.job_path(&id));
                let _ = fs::remove_file(lock_path);
                None
            })
            .collect();
        JobList { jobs }
    }
}

/// Waits for a lock that lasts as long as the returned file.
fn lock(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    flock(&file, FlockOperation::LockExclusive)?;
    Ok(file)
}

fn ensure_idle(running: &JobList, source: &Source) -> Result<()> {
    let mut jobs = running.jobs.iter();
    match jobs.find(|job| same_file(job.source.root(), source.root())) {
        Some(busy) => Err(Error::SourceBusy {
            name: source.name.clone(),
            job_id: busy.job_id.to_string(),
        }),
        None => Ok(()),
    }
}

/// This process's entry in the job list. Dropping it removes the entry.
pub(crate) struct RunningJob {
    pub job: Job,
    path: PathBuf,
    lock_path: PathBuf,
    _lock: File,
}

impl RunningJob {
    pub fn update(&mut self, progress: Progress) {
        self.job.progress = progress;
        // Status is for display. A copy must not fail because it is stale.
        let _ = self.save();
    }

    fn save(&self) -> io::Result<()> {
        replace_file(&self.path, &to_json(&self.job))
    }
}

impl Drop for RunningJob {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_file(&self.lock_path);
    }
}

pub(crate) fn save_manifest(destination: &Path, report: &Report) -> io::Result<()> {
    let name = format!("{}.json", report.summary.job_id);
    replace_file_durably(
        &destination.join(MANIFEST_FOLDER).join(name),
        &to_json(report),
    )
}

/// The reports a destination carries, oldest first.
pub(crate) fn manifests_in(destination: &Path) -> Vec<Report> {
    let folder = destination.join(MANIFEST_FOLDER);
    let mut ids = ids_in(&folder);
    ids.sort_unstable();
    ids.iter()
        .filter_map(|id| read_json(&folder.join(format!("{id}.json"))))
        .collect()
}

fn ids_in(folder: &Path) -> Vec<JobId> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()?.strip_suffix(".json")?.parse().ok()
        })
        .collect()
}

pub(crate) fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

pub(crate) fn to_json(value: &impl Serialize) -> Vec<u8> {
    let mut json = serde_json::to_vec_pretty(value).expect("FrameHarbor's types are plain data");
    json.push(b'\n');
    json
}
