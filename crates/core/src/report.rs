use serde::{Deserialize, Serialize};

use crate::job::JobId;
use crate::media::Kind;
use crate::scan::Tally;
use crate::source::Source;
use crate::time::LocalTime;

pub(crate) const REPORT_VERSION: u32 = 1;
pub(crate) const HASH_NAME: &str = "blake3";

/// The full record of one ingest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    #[serde(flatten)]
    pub summary: ReportSummary,
    pub files: Vec<ReportFile>,
}

/// A report without its file list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportSummary {
    pub version: u32,
    pub job_id: JobId,
    pub started_at: LocalTime,
    pub finished_at: LocalTime,
    pub duration_secs: f64,
    pub outcome: Outcome,
    pub error: Option<String>,
    pub source: Source,
    pub destinations: Vec<ReportDestination>,
    pub layout: String,
    pub name: Option<String>,
    pub totals: Totals,
    pub bytes_per_sec: u64,
    pub hash: String,
    pub ejected: bool,
    /// Files that appeared on the source during the job and were not copied.
    /// `None` if the job ended without looking for them.
    #[serde(default)]
    pub added_files: Option<u64>,
}

impl Report {
    /// Records that something went wrong after the files were copied.
    pub(crate) fn distrust(&mut self, reason: String) {
        if self.summary.outcome == Outcome::Verified {
            self.summary.outcome = Outcome::Incomplete;
            self.summary.error = Some(reason);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Every file is verified or already existed in every destination.
    Verified,
    /// Some files failed.
    Incomplete,
    Cancelled,
    /// The job could not run to the end.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportDestination {
    pub path: String,
    pub verified: Tally,
    pub existing: Tally,
    pub failed: Tally,
    /// The ASC MHL manifests this job wrote, relative to `path`.
    #[serde(default)]
    pub mhl: Vec<String>,
    /// Why files are missing from those manifests.
    #[serde(default)]
    pub mhl_error: Option<String>,
}

/// Counts of source files. After a cancelled or failed job the three states
/// can add up to less than `files`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    pub files: u64,
    pub bytes: u64,
    pub verified: u64,
    pub existing: u64,
    pub failed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportFile {
    pub path: String,
    pub bytes: u64,
    pub kind: Kind,
    pub captured: LocalTime,
    pub hash: Option<String>,
    /// The xxh64 hash of the same bytes, in 16 hex digits.
    #[serde(default)]
    pub xxh64: Option<String>,
    /// Only destinations the job got to for this file.
    pub copies: Vec<ReportCopy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportCopy {
    /// Index into the report's `destinations`.
    pub destination: usize,
    pub to: String,
    pub status: CopyStatus,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyStatus {
    Verified,
    Existing,
    Failed,
}

/// The document `frameharbor history --json` prints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportList {
    pub reports: Vec<ReportSummary>,
}
