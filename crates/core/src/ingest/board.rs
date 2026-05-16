use std::collections::HashMap;
use std::time::Instant;

use super::pipeline::{Counters, Update};
use super::{IngestEvent, Phase, Progress};
use crate::hash::Digests;
use crate::job::JobId;
use crate::plan::{Plan, PlannedFile};
use crate::progress::{Countdown, Rate, fraction};
use crate::report::{
    CopyStatus, HASH_NAME, Outcome, REPORT_VERSION, Report, ReportCopy, ReportDestination,
    ReportFile, ReportSummary, Totals,
};
use crate::scan::{MediaFile, Tally};
use crate::time::LocalTime;

/// Collects results as they arrive and derives events, progress and the report
/// from them.
pub(super) struct Board<'a> {
    plan: &'a Plan,
    clock: Instant,
    results: Vec<FileResult>,
    files_done: u64,
    /// Bytes over all destinations: already there, and to be copied.
    existing_bytes: u64,
    work_bytes: u64,
    /// Copies made of each source byte that is copied at all.
    fan_out: f64,
    copy_rate: Rate,
    verify_rate: Rate,
    work_rate: Rate,
    countdown: Countdown,
    latest: Progress,
}

struct FileResult {
    digests: Option<Digests>,
    copies: Vec<Option<ReportCopy>>,
}

impl FileResult {
    /// `None` until every copy is settled. One failure outweighs the rest.
    fn status(&self) -> Option<CopyStatus> {
        let mut status = CopyStatus::Existing;
        for copy in &self.copies {
            match (copy.as_ref()?.status, status) {
                (CopyStatus::Failed, _) => status = CopyStatus::Failed,
                (CopyStatus::Verified, CopyStatus::Existing) => status = CopyStatus::Verified,
                _ => {}
            }
        }
        Some(status)
    }

    fn error(&self) -> Option<String> {
        self.copies
            .iter()
            .flatten()
            .find_map(|copy| copy.error.clone())
    }
}

impl<'a> Board<'a> {
    pub fn new(plan: &'a Plan, clock: Instant) -> Self {
        let results = plan.files.iter().map(FileResult::new).collect();
        let sum = |tally: fn(&crate::plan::PlannedDestination) -> Tally| -> u64 {
            plan.destinations.iter().map(|d| tally(d).bytes).sum()
        };
        let work_bytes = sum(|destination| destination.copy);
        let source_bytes: u64 = plan
            .files
            .iter()
            .filter(|planned| planned.copies.iter().any(|copy| !copy.existing))
            .map(|planned| planned.file.bytes)
            .sum();
        let total = plan.total();
        Self {
            plan,
            clock,
            results,
            files_done: 0,
            existing_bytes: sum(|destination| destination.existing),
            work_bytes,
            fan_out: (work_bytes as f64 / source_bytes.max(1) as f64).max(1.0),
            copy_rate: Rate::default(),
            verify_rate: Rate::default(),
            work_rate: Rate::default(),
            countdown: Countdown::default(),
            latest: Progress {
                files_total: total.files,
                bytes_total: total.bytes,
                ..Progress::default()
            },
        }
    }

    /// Events for the files that need no copying anywhere.
    pub fn settle_existing(&mut self) -> Vec<IngestEvent> {
        (0..self.results.len())
            .filter_map(|index| self.settled_event(index))
            .collect()
    }

    /// Records a result. Gives an event if it was the last one for its file.
    pub fn apply(&mut self, update: Update) -> Option<IngestEvent> {
        match update {
            Update::Hashed { file, digests } => {
                self.results[file].digests = Some(digests);
                None
            }
            Update::Settled { file, copy } => {
                let slot = copy.destination;
                self.results[file].copies[slot] = Some(copy);
                self.settled_event(file)
            }
        }
    }

    fn settled_event(&mut self, index: usize) -> Option<IngestEvent> {
        let result = &self.results[index];
        let status = result.status()?;
        self.files_done += 1;
        Some(IngestEvent::File {
            path: self.plan.files[index].file.path.clone(),
            status,
            error: result.error(),
        })
    }

    pub fn is_settled(&self) -> bool {
        self.files_done == self.latest.files_total
    }

    /// Compares the plan with what is on the source now. Fails every file that
    /// is no longer the one that was planned, and gives an event for each.
    pub fn recheck(&mut self, found: &[MediaFile]) -> Vec<IngestEvent> {
        let found: HashMap<&str, &MediaFile> = found
            .iter()
            .map(|file| (file.path.as_str(), file))
            .collect();
        let mut events = Vec::new();
        for (result, planned) in self.results.iter_mut().zip(&self.plan.files) {
            let file = &planned.file;
            let error = match found.get(file.path.as_str()) {
                Some(now) if (now.bytes, now.modified) == (file.bytes, file.modified) => continue,
                Some(_) => "Source file changed during the ingest.",
                None => "Source file disappeared during the ingest.",
            };
            let had_failed = result.status() == Some(CopyStatus::Failed);
            for copy in result.copies.iter_mut().flatten() {
                if copy.status != CopyStatus::Failed {
                    copy.status = CopyStatus::Failed;
                    copy.error = Some(error.to_owned());
                }
            }
            if !had_failed {
                events.push(IngestEvent::File {
                    path: file.path.clone(),
                    status: CopyStatus::Failed,
                    error: result.error(),
                });
            }
        }
        events
    }

    pub fn progress(&mut self, counters: &Counters) -> Progress {
        let now = self.clock.elapsed();
        let (copied, verified) = (counters.copied(), counters.verified());
        self.copy_rate.sample(now, copied);
        self.verify_rate.sample(now, verified);
        self.work_rate.sample(now, copied + verified);

        // Reading back costs about as much as writing, so each copied byte
        // counts twice: once written, once verified.
        let (done, all) = (copied + verified, 2 * self.work_bytes);
        let (phase, rate) = if counters.copying() {
            (Phase::Copying, &self.copy_rate)
        } else {
            (Phase::Verifying, &self.verify_rate)
        };
        let destinations = self.plan.destinations.len().max(1) as u64;
        self.latest = Progress {
            phase,
            fraction: if self.work_bytes == 0 {
                fraction(self.files_done, self.latest.files_total)
            } else {
                fraction(done, all)
            },
            files_done: self.files_done,
            bytes_copied: (self.existing_bytes + copied) / destinations,
            bytes_verified: (self.existing_bytes + verified) / destinations,
            bytes_per_sec: rate.get().map(|rate| (rate / self.fan_out) as u64),
            eta_secs: self
                .countdown
                .update(now, all.saturating_sub(done), self.work_rate.get()),
            current: counters
                .current()
                .map(|index| self.plan.files[index].file.path.clone()),
            ..self.latest
        };
        self.latest.clone()
    }

    /// The last progress event. It keeps the point a cancelled job reached.
    pub fn finishing(&mut self) -> Progress {
        self.latest.phase = Phase::Finishing;
        self.latest.files_done = self.files_done;
        self.latest.bytes_per_sec = Some(self.average_speed());
        self.latest.eta_secs = Some(0);
        self.latest.current = None;
        if self.is_settled() {
            self.latest.fraction = 1.0;
        }
        self.latest.clone()
    }

    /// Source bytes copied and verified per second over the whole job.
    fn average_speed(&self) -> u64 {
        let bytes: u64 = self
            .results
            .iter()
            .zip(&self.plan.files)
            .filter(|(result, _)| {
                let mut copies = result.copies.iter().flatten();
                copies.any(|copy| copy.status == CopyStatus::Verified)
            })
            .map(|(_, planned)| planned.file.bytes)
            .sum();
        (bytes as f64 / self.clock.elapsed().as_secs_f64().max(1e-3)) as u64
    }

    pub fn report(
        self,
        job_id: &JobId,
        started_at: LocalTime,
        failure: Option<String>,
        cancelled: bool,
    ) -> Report {
        let bytes_per_sec = self.average_speed();
        let duration = self.clock.elapsed().as_secs_f64();
        let total = self.plan.total();
        let mut totals = Totals {
            files: total.files,
            bytes: total.bytes,
            ..Totals::default()
        };
        let mut destinations: Vec<ReportDestination> = self
            .plan
            .destinations
            .iter()
            .map(|destination| ReportDestination {
                path: destination.path.clone(),
                verified: Tally::default(),
                existing: Tally::default(),
                failed: Tally::default(),
                mhl: Vec::new(),
                mhl_error: None,
            })
            .collect();
        for (result, planned) in self.results.iter().zip(&self.plan.files) {
            match result.status() {
                Some(CopyStatus::Verified) => totals.verified += 1,
                Some(CopyStatus::Existing) => totals.existing += 1,
                Some(CopyStatus::Failed) => totals.failed += 1,
                None => {}
            }
            for copy in result.copies.iter().flatten() {
                let destination = &mut destinations[copy.destination];
                let tally = match copy.status {
                    CopyStatus::Verified => &mut destination.verified,
                    CopyStatus::Existing => &mut destination.existing,
                    CopyStatus::Failed => &mut destination.failed,
                };
                tally.add(planned.file.bytes);
            }
        }
        let settled = totals.verified + totals.existing + totals.failed == totals.files;
        let outcome = if failure.is_some() {
            Outcome::Failed
        } else if cancelled && !settled {
            Outcome::Cancelled
        } else if totals.failed > 0 || !settled {
            Outcome::Incomplete
        } else {
            Outcome::Verified
        };
        let files = self
            .results
            .into_iter()
            .zip(&self.plan.files)
            .map(|(result, planned)| result.into_report(planned))
            .collect();
        Report {
            summary: ReportSummary {
                version: REPORT_VERSION,
                job_id: job_id.clone(),
                started_at,
                finished_at: LocalTime::now(),
                duration_secs: (duration * 10.0).round() / 10.0,
                outcome,
                error: failure,
                source: self.plan.source.clone(),
                destinations,
                layout: self.plan.layout.to_string(),
                name: self.plan.name.clone(),
                totals,
                bytes_per_sec,
                hash: HASH_NAME.to_owned(),
                ejected: false,
                added_files: None,
            },
            files,
        }
    }
}

impl FileResult {
    fn new(planned: &PlannedFile) -> Self {
        let copies = planned
            .copies
            .iter()
            .enumerate()
            .map(|(destination, copy)| {
                copy.existing.then(|| ReportCopy {
                    destination,
                    to: copy.to.clone(),
                    status: CopyStatus::Existing,
                    error: None,
                })
            })
            .collect();
        Self {
            digests: planned.digests,
            copies,
        }
    }

    fn into_report(self, planned: &PlannedFile) -> ReportFile {
        ReportFile {
            path: planned.file.path.clone(),
            bytes: planned.file.bytes,
            kind: planned.file.kind,
            captured: planned.file.captured.clone(),
            hash: self
                .digests
                .map(|digests| digests.blake3.to_hex().to_string()),
            xxh64: self.digests.map(|digests| digests.xxh64_hex()),
            copies: self.copies.into_iter().flatten().collect(),
        }
    }
}
