use std::path::PathBuf;
use std::process::ExitCode;

use frameharbor_core::{
    CancelToken, CopyStatus, IngestEvent, IngestOptions, JobId, Outcome, Phase, PlanOptions,
    Progress, Report, Result, Store, human_size, ingest,
};

use super::browse::source_title;
use super::detach::{self, Started};
use super::reports::outcome_text;
use super::{cancel_on_signal, notify};
use crate::args::IngestArgs;
use crate::live::{Frame, LiveLine};
use crate::output::{Output, print};
use crate::text::{Colour, Style, duration, files, printable, speed};
use crate::{CANCELLED, FAILURE};

pub fn run(output: Output, args: IngestArgs) -> Result<ExitCode> {
    let store = Store::from_env()?;
    if args.detach {
        let started = start(&store, args, &CancelToken::new())?;
        output.document(&started, |_| format!("{}\n", started.job_id));
        return Ok(ExitCode::SUCCESS);
    }

    let Request {
        source,
        plan,
        options,
        notify,
    } = Request::new(&store, args)?;
    let cancel = cancel_on_signal()?;
    let mut screen = Screen::new(output);
    let result = ingest(&store, &source, &plan, &options, &cancel, &mut |event| {
        screen.show(event)
    });
    if notify {
        notify::job_ended(&source, &result);
    }
    let report = result?;
    if options.eject && report.summary.outcome == Outcome::Verified && !report.summary.ejected {
        output.warning(&format!("{} was not ejected.", report.summary.source.name));
    }
    Ok(exit_code(&report))
}

/// Starts an ingest in the background, whether or not `args` ask for that.
pub fn start(store: &Store, args: IngestArgs, cancel: &CancelToken) -> Result<Started> {
    detach::start(store, &Request::new(store, args)?, cancel)
}

/// An ingest to run, with everything that was not given filled in from the
/// config.
pub(super) struct Request {
    pub source: PathBuf,
    pub plan: PlanOptions,
    pub options: IngestOptions,
    pub notify: bool,
}

impl Request {
    fn new(store: &Store, args: IngestArgs) -> Result<Self> {
        let config = store.config()?;
        Ok(Self {
            source: args.source,
            plan: args.plan.resolve(&config)?,
            options: IngestOptions {
                job_id: args.job_id.unwrap_or_else(JobId::generate),
                eject: args.eject.unwrap_or(config.eject),
                mhl: config.mhl && !args.no_mhl,
                ..IngestOptions::default()
            },
            notify: args.notify,
        })
    }
}

fn exit_code(report: &Report) -> ExitCode {
    match report.summary.outcome {
        Outcome::Verified => ExitCode::SUCCESS,
        Outcome::Incomplete | Outcome::Failed => ExitCode::from(FAILURE),
        Outcome::Cancelled => ExitCode::from(CANCELLED),
    }
}

/// Shows events as JSON lines, or as text with a live progress line.
struct Screen {
    output: Output,
    live: LiveLine,
}

impl Screen {
    fn new(output: Output) -> Self {
        Self {
            output,
            live: LiveLine::new(output.style),
        }
    }

    fn show(&mut self, event: &IngestEvent) {
        if self.output.json {
            self.output.json_line(event);
            return;
        }
        let style = self.output.style;
        match event {
            IngestEvent::Started {
                job_id,
                source,
                files: count,
                bytes,
                ..
            } => print(&format!(
                "{}\n{}, {}  {}\n\n",
                source_title(source, style),
                files(*count),
                human_size(*bytes),
                style.paint(Colour::Dim, &format!("job {job_id}")),
            )),
            IngestEvent::Progress(progress) => self.live.draw(&frame(progress)),
            IngestEvent::File {
                path,
                status: CopyStatus::Failed,
                error,
            } => {
                self.live.clear();
                print(&failure_line(path, error.as_deref(), style));
            }
            IngestEvent::File { .. } => {}
            IngestEvent::Finished { report } => {
                self.live.clear();
                print(&outcome_text(report, style));
            }
        }
    }
}

fn failure_line(path: &str, error: Option<&str>, style: Style) -> String {
    let mark = style.paint(Colour::Red, "failed");
    format!("{mark}  {}  {}\n", printable(path), error.unwrap_or(""))
}

fn frame(progress: &Progress) -> Frame<'_> {
    let (label, done) = match progress.phase {
        Phase::Copying => ("Copying", progress.bytes_copied),
        Phase::Verifying => ("Verifying", progress.bytes_verified),
        Phase::Finishing => ("Finishing", progress.bytes_verified),
    };
    let mut details = format!(
        "{} of {}",
        human_size(done),
        human_size(progress.bytes_total)
    );
    if progress.phase != Phase::Finishing {
        if let Some(rate) = progress.bytes_per_sec {
            details.push_str(&format!("  {}", speed(rate)));
        }
        if let Some(eta) = progress.eta_secs {
            details.push_str(&format!("  {} left", duration(eta)));
        }
    }
    Frame {
        label,
        fraction: progress.fraction,
        details,
        current: progress.current.as_deref(),
    }
}
