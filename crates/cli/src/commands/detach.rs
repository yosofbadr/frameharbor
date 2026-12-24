use std::env;
use std::io;
use std::os::unix::process::CommandExt;
use std::path;
use std::process::{Child, Command, Stdio};
use std::thread::{self, sleep};
use std::time::Duration;

use frameharbor_core::{CancelToken, IngestOptions, JobId, Kind, PlanOptions, Result, Store, plan};
use serde::Serialize;

use super::ingest::Request;
use super::io_error;

const START_POLL: Duration = Duration::from_millis(10);

/// The document `frameharbor ingest --detach --json` prints.
#[derive(Serialize)]
pub struct Started {
    pub job_id: JobId,
}

/// Starts the ingest in a process of its own.
///
/// Problems that can be known in advance are reported here, because nobody
/// sees what the background process prints.
pub fn start(store: &Store, request: &Request, cancel: &CancelToken) -> Result<Started> {
    let quick = PlanOptions {
        rehash_existing: false,
        ..request.plan.clone()
    };
    let plan = plan(&request.source, &quick, cancel)?;
    plan.ensure_ready()?;
    store.ensure_idle(&plan.source)?;

    let failed = |error| io_error("Cannot start the background job", error);
    let mut child = command(store, request)
        .and_then(|mut command| command.spawn())
        .map_err(failed)?;
    if !wait_until_registered(store, &request.options, &mut child).map_err(failed)? {
        // Another ingest of the same source may have started in the meantime.
        store.ensure_idle(&plan.source)?;
        return Err(failed(io::Error::other("it ended before copying anything")));
    }
    // The MCP server outlives its ingests, and a process that ended stays
    // around until its parent asks for its exit code.
    thread::spawn(move || child.wait());
    Ok(Started {
        job_id: request.options.job_id.clone(),
    })
}

fn command(store: &Store, request: &Request) -> io::Result<Command> {
    let Request {
        source,
        plan,
        options,
        notify,
    } = request;
    let mut command = Command::new(env::current_exe()?);
    command.arg("ingest");
    for destination in &plan.destinations {
        command.arg("--to").arg(path::absolute(destination)?);
    }
    command.arg(format!("--layout={}", plan.layout));
    if let Some(name) = &plan.name {
        command.arg(format!("--name={name}"));
    }
    if let Some(camera) = &plan.camera {
        command.arg(format!("--camera={camera}"));
    }
    if let Some(kinds) = &plan.only {
        let kinds: Vec<&str> = kinds.iter().copied().map(Kind::as_str).collect();
        command.arg(format!("--only={}", kinds.join(",")));
    }
    if plan.rehash_existing {
        command.arg("--rehash-existing");
    }
    if !options.mhl {
        command.arg("--no-mhl");
    }
    if *notify {
        command.arg("--notify");
    }
    command
        .arg(format!("--eject={}", options.eject))
        .arg(format!("--job-id={}", options.job_id))
        .arg("--")
        .arg(path::absolute(source)?)
        // Relative paths mean something else in the child.
        .env("FRAMEHARBOR_HOME", path::absolute(store.root())?)
        // A current directory on the card would keep it from being ejected.
        .current_dir("/")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

/// Waits until `status` or `history` can find the job. Returns `false` if the
/// process ended without leaving a trace.
fn wait_until_registered(
    store: &Store,
    options: &IngestOptions,
    child: &mut Child,
) -> io::Result<bool> {
    loop {
        let ended = child.try_wait()?.is_some();
        let is_running = store
            .running_jobs()
            .is_ok_and(|list| list.jobs.iter().any(|job| job.job_id == options.job_id));
        if is_running || store.has_report(&options.job_id) {
            return Ok(true);
        }
        if ended {
            return Ok(false);
        }
        sleep(START_POLL);
    }
}
