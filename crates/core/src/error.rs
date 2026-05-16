use std::io;
use std::path::PathBuf;

use crate::plan::Problem;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("No such folder: {}", .0.display())]
    SourceNotFound(PathBuf),
    #[error("Cannot read {}: {reason}", .path.display())]
    SourceNotReadable { path: PathBuf, reason: String },
    #[error("{name} is already being ingested by job {job_id}.")]
    SourceBusy { name: String, job_id: String },
    #[error("No destination. Pass --to or set one with `frameharbor config set destinations`.")]
    NoDestination,
    #[error("{}", first_message(.0))]
    NotReady(Vec<Problem>),
    #[error("No report found for {0}.")]
    ReportNotFound(String),
    #[error("No running job {0}.")]
    JobNotFound(String),
    #[error("Invalid layout: {0}")]
    InvalidLayout(String),
    #[error("Invalid config at {}: {reason}", .path.display())]
    InvalidConfig { path: PathBuf, reason: String },
    #[error("Cancelled.")]
    Cancelled,
    #[error("{action}: {}", describe(.source))]
    Io { action: String, source: io::Error },
}

impl Error {
    /// The stable identifier used in JSON error objects.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::SourceNotFound(_) => "source_not_found",
            Self::SourceNotReadable { .. } => "source_not_readable",
            Self::SourceBusy { .. } => "source_busy",
            Self::NoDestination => "no_destination",
            Self::NotReady(_) => "not_ready",
            Self::ReportNotFound(_) => "report_not_found",
            Self::JobNotFound(_) => "job_not_found",
            Self::InvalidLayout(_) => "invalid_layout",
            Self::InvalidConfig { .. } => "invalid_config",
            Self::Cancelled => "cancelled",
            Self::Io { .. } => "io",
        }
    }
}

fn first_message(problems: &[Problem]) -> &str {
    problems
        .first()
        .map_or("The plan is not ready.", |problem| &problem.message)
}

pub(crate) trait IoContext<T> {
    fn context(self, action: impl FnOnce() -> String) -> Result<T>;
}

impl<T> IoContext<T> for io::Result<T> {
    fn context(self, action: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|source| Error::Io {
            action: action(),
            source,
        })
    }
}

/// The error text without Rust's "(os error 28)" suffix, for people to read.
pub(crate) fn describe(error: &io::Error) -> String {
    let text = error.to_string();
    match text.find(" (os error ") {
        Some(end) => text[..end].to_owned(),
        None => text,
    }
}
