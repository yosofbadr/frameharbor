use std::path::Path;
use std::process::{Command, Stdio};

use frameharbor_core::{Outcome, Report, Result, human_size};

use crate::text::{files, printable};

/// The text arrives as arguments and is never part of the script, so a card
/// named like a piece of AppleScript is only ever displayed.
const SCRIPT: &str = "on run {message, heading}
    display notification message with title heading
end run";

/// Tells the user how an ingest ended. Failing to do so changes nothing about
/// the ingest, so errors are ignored.
pub fn job_ended(source: &Path, result: &Result<Report>) {
    let (heading, message) = describe(source, result);
    let _ = Command::new("/usr/bin/osascript")
        .args(["-e", SCRIPT, "--"])
        .arg(message)
        .arg(heading)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn describe(source: &Path, result: &Result<Report>) -> (String, String) {
    let report = match result {
        Ok(report) => &report.summary,
        Err(error) => {
            let name = source.file_name().unwrap_or(source.as_os_str());
            let heading = format!("{} was not ingested", name.to_string_lossy());
            return (printable(&heading), printable(&error.to_string()));
        }
    };
    let name = printable(&report.source.name);
    let totals = &report.totals;
    let failed = format!("{} of {} failed.", totals.failed, files(totals.files));
    match report.outcome {
        Outcome::Verified => {
            let ejected = if report.ejected { ". Ejected." } else { "." };
            (
                format!("{name} is verified"),
                format!(
                    "{}, {}{ejected}",
                    files(totals.files),
                    human_size(totals.bytes)
                ),
            )
        }
        Outcome::Incomplete => (
            format!("{name} is incomplete"),
            report.error.clone().unwrap_or(failed),
        ),
        Outcome::Cancelled => (
            format!("{name} was cancelled"),
            "Ingest it again to copy the rest.".to_owned(),
        ),
        Outcome::Failed => (
            format!("{name} stopped early"),
            report.error.clone().unwrap_or(failed),
        ),
    }
}
