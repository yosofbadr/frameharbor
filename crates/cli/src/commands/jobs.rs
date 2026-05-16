use frameharbor_core::{Error, JobId, JobList, Result, Store};
use serde_json::json;

use crate::output::Output;
use crate::text::{Style, Table, duration, printable};

pub fn status(output: Output) -> Result<()> {
    let list = Store::from_env()?.running_jobs()?;
    output.document(&list, |style| job_table(&list, style));
    Ok(())
}

pub fn cancel(output: Output, job: &str) -> Result<()> {
    let id: JobId = job
        .parse()
        .map_err(|_| Error::JobNotFound(job.to_owned()))?;
    Store::from_env()?.cancel_job(&id)?;
    output.document(&json!({}), |_| format!("Cancelling {id}.\n"));
    Ok(())
}

fn job_table(list: &JobList, style: Style) -> String {
    if list.jobs.is_empty() {
        return "No ingest is running.\n".to_owned();
    }
    let mut table = Table::new(&[3, 4]);
    table.header(style, ["JOB", "SOURCE", "PHASE", "DONE", "LEFT"]);
    for job in &list.jobs {
        let progress = &job.progress;
        table.row([
            job.job_id.to_string(),
            printable(&job.source.name),
            progress.phase.to_string(),
            format!("{:.0}%", (progress.fraction * 100.0).floor()),
            progress.eta_secs.map_or_else(|| "-".to_owned(), duration),
        ]);
    }
    table.render()
}
