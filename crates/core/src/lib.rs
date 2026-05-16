//! The engine behind FrameHarbor: scan a camera card, plan where its files go,
//! copy them to one or more destinations, verify every copy and keep a report.
//!
//! ```no_run
//! use std::path::{Path, PathBuf};
//!
//! use frameharbor_core::{CancelToken, IngestOptions, PlanOptions, Store, ingest};
//!
//! let report = ingest(
//!     &Store::from_env()?,
//!     Path::new("/Volumes/EOS_DIGITAL"),
//!     &PlanOptions {
//!         destinations: vec![PathBuf::from("/Volumes/Photos/Ingest")],
//!         ..PlanOptions::default()
//!     },
//!     &IngestOptions::default(),
//!     &CancelToken::new(),
//!     &mut |event| println!("{event:?}"),
//! )?;
//! println!("{:?}", report.summary.outcome);
//! # Ok::<(), frameharbor_core::Error>(())
//! ```

#![forbid(unsafe_code)]

mod camera;
mod cancel;
mod disk;
mod error;
mod hash;
mod ingest;
mod job;
mod last_ingest;
mod layout;
mod media;
mod mhl;
mod plan;
mod progress;
mod queue;
mod report;
mod scan;
mod size;
mod source;
mod store;
mod time;
mod verify;

pub use cancel::CancelToken;
pub use error::{Error, Result};
pub use hash::Digests;
pub use ingest::{IngestEvent, IngestOptions, Phase, Progress, ingest};
#[doc(hidden)]
pub use ingest::{Probe, Step};
pub use job::{Job, JobId, JobList};
pub use last_ingest::LastIngest;
pub use layout::{
    Layout, LayoutCheck, LayoutList, LayoutSummary, PRESETS, Preset, TokenSummary, check_layout,
    list_layouts,
};
pub use media::Kind;
pub use plan::{
    FolderSummary, Plan, PlanEntry, PlanOptions, PlanSummary, PlannedCopy, PlannedDestination,
    PlannedFile, Problem, ProblemCode, plan,
};
pub use report::{
    CopyStatus, Outcome, Report, ReportCopy, ReportDestination, ReportFile, ReportList,
    ReportSummary, Totals,
};
pub use scan::{
    CaptureRange, DaySummary, Inventory, KindSummary, MediaFile, ScanEntry, ScanSummary, Skipped,
    Tally, scan,
};
pub use size::human_size;
pub use source::{Source, SourceEntry, SourceList, list_sources};
pub use store::{Config, MANIFEST_FOLDER, Store};
pub use time::LocalTime;
pub use verify::{FileRef, VerifyEvent, VerifyProgress, VerifyResult, VerifyTarget, verify};
