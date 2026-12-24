use frameharbor_core::{
    CopyStatus, Error, JobId, LocalTime, Report, ReportList, ReportSummary, Result, Store,
    human_size,
};

use super::browse::source_title;
use crate::output::Output;
use crate::text::{Colour, Style, Table, files, printable, speed, tally};

pub fn history(output: Output, limit: Option<usize>) -> Result<()> {
    let list = Store::from_env()?.history(limit);
    output.document(&list, |style| history_table(&list, style));
    Ok(())
}

pub fn show(output: Output, job: &str) -> Result<()> {
    let report = find(&Store::from_env()?, job)?;
    output.document(&report, |style| report_text(&report, style));
    Ok(())
}

pub fn find(store: &Store, job: &str) -> Result<Report> {
    let id: JobId = job
        .parse()
        .map_err(|_| Error::ReportNotFound(job.to_owned()))?;
    store.report(&id)
}

/// What an ingest did, as the last lines of `ingest` and the first of `show`.
pub fn outcome_text(report: &ReportSummary, style: Style) -> String {
    let totals = &report.totals;
    let done = totals.verified + totals.existing;
    let amount = if done == totals.files {
        format!("{}, {}", files(totals.files), human_size(totals.bytes))
    } else {
        format!("{done} of {}", files(totals.files))
    };
    let mut text = format!(
        "{}  {amount} in {:.1}s",
        style.outcome(report.outcome),
        report.duration_secs
    );
    if report.bytes_per_sec > 0 {
        text.push_str(&format!(", {}", speed(report.bytes_per_sec)));
    }
    text.push('\n');
    if let Some(error) = &report.error {
        text.push_str(&format!("  {}\n", style.paint(Colour::Red, error)));
    }
    for destination in &report.destinations {
        text.push_str(&format!("  {}\n", printable(&destination.path)));
        for (count, label, colour) in [
            (destination.verified, "copied and verified", None),
            (destination.existing, "already there", None),
            (destination.failed, "failed", Some(Colour::Red)),
        ] {
            if count.files > 0 {
                let line = format!("{} {label}", tally(count));
                let line = colour.map_or_else(|| line.clone(), |colour| style.paint(colour, &line));
                text.push_str(&format!("    {line}\n"));
            }
        }
        if let Some(error) = &destination.mhl_error {
            let line = format!("no ASC MHL manifest: {}", printable(error));
            text.push_str(&format!("    {}\n", style.paint(Colour::Yellow, &line)));
        }
    }
    if let Some(added @ 1..) = report.added_files {
        let were = if added == 1 { "was" } else { "were" };
        let line = format!(
            "{} {were} added to {} during the copy. Ingest again to copy {}.",
            files(added),
            printable(&report.source.name),
            if added == 1 { "it" } else { "them" }
        );
        text.push_str(&format!("  {}\n", style.paint(Colour::Yellow, &line)));
    }
    if report.ejected {
        text.push_str(&format!(
            "  {} is ejected\n",
            printable(&report.source.name)
        ));
    }
    text
}

fn history_table(list: &ReportList, style: Style) -> String {
    if list.reports.is_empty() {
        return "No ingests yet.\n".to_owned();
    }
    let mut table = Table::new(&[3, 4]);
    table.header(
        style,
        ["JOB", "STARTED", "SOURCE", "FILES", "SIZE", "OUTCOME"],
    );
    for report in &list.reports {
        table.row([
            report.job_id.to_string(),
            minutes(&report.started_at),
            printable(&report.source.name),
            report.totals.files.to_string(),
            human_size(report.totals.bytes),
            style.outcome(report.outcome),
        ]);
    }
    table.render()
}

fn report_text(report: &Report, style: Style) -> String {
    let summary = &report.summary;
    let mut table = Table::indented(&[2]);
    for file in &report.files {
        for copy in &file.copies {
            let (colour, status) = match copy.status {
                CopyStatus::Verified => (Colour::Green, "verified"),
                CopyStatus::Existing => (Colour::Dim, "existing"),
                CopyStatus::Failed => (Colour::Red, "failed"),
            };
            let note = copy.error.clone().unwrap_or_default();
            table.row([
                style.paint(colour, status),
                printable(&copy.to),
                human_size(file.bytes),
                note,
            ]);
        }
    }
    format!(
        "{}\n{}, layout {}\n\n{}\n{}",
        source_title(&summary.source, style),
        minutes(&summary.started_at),
        summary.layout,
        outcome_text(summary, style),
        table.render()
    )
}

/// `2026-05-13 15:15`
pub fn minutes(time: &LocalTime) -> String {
    let text = time.to_string();
    text[..16].replace('T', " ")
}
