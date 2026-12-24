//! The tools: what an agent reads about each one, and what a call does.

use std::path::{Path, PathBuf};

use frameharbor_core::{
    CancelToken, CopyStatus, Error, ReportList, Store, VerifyEvent, VerifyTarget, check_layout,
    list_layouts, list_sources, scan, verify,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::protocol::Object;
use crate::args::{IngestArgs, PlanArgs};
use crate::commands::{ingest, jobs, plan, reports, verify::parse_target};
use crate::output::error_document;

/// Agents rarely mean all of the history, and it only grows.
const HISTORY_LIMIT: usize = 20;

pub struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    effect: Effect,
    properties: fn() -> Value,
    required: &'static [&'static str],
    run: fn(Object, &CancelToken, OnProgress<'_>) -> Result<Value, Failure>,
}

/// Takes the part that is done, from 0 to 1.
type OnProgress<'a> = &'a mut dyn FnMut(f64);

/// What a call does to the machine, for the tool's annotations.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
    /// Changes nothing.
    Reads,
    /// Creates files and never replaces or removes one.
    Adds,
    /// Ends work that is going on.
    Stops,
}

enum Failure {
    Engine(Error),
    /// The arguments do not fit the tool, which only MCP callers can get wrong
    /// in this way.
    Arguments(String),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Engine(error)
    }
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "list_sources",
        title: "List cards and drives",
        description: "\
List the volumes mounted on this Mac that could be a camera card. Use it first, to find the path \
of the card to copy.

Returns `sources`. `is_card` is true for a camera card. `last_ingest` tells when a card was last \
copied and with what outcome: if that was \"verified\", tell the user before copying it again.",
        effect: Effect::Reads,
        properties: || json!({}),
        required: &[],
        run: |arguments, _, _| {
            let NoArguments {} = parse(arguments)?;
            document(&list_sources(&Store::from_env()?)?)
        },
    },
    Tool {
        name: "scan_card",
        title: "Show what is on a card",
        description: "\
Count what is on a camera card or in a folder, without copying anything. Use it to answer \
questions about a card, such as how many photos it holds or from which days. To prepare a copy, \
use plan_ingest instead.

Returns the camera, the number and size of files per kind and per capture day, and the entries \
that were skipped.",
        effect: Effect::Reads,
        properties: || {
            json!({
                "source": source_schema(),
                "files": flag_schema("Also list every file. Long for a full card."),
            })
        },
        required: &["source"],
        run: |arguments, cancel, _| {
            let ScanArguments { source, files } = parse(arguments)?;
            require_absolute("source", &source)?;
            document(&scan(&source, cancel)?.summary(files))
        },
    },
    Tool {
        name: "plan_ingest",
        title: "Plan a copy",
        description: "\
Show what start_ingest would do with the same arguments, without copying anything. Use it before \
every ingest and tell the user where the files will go.

Returns `ready`, the `destinations` with the space they need and have, the `folders` that files go \
to, and what is already there. If `ready` is false, `problems` says why and an ingest would be \
refused.",
        effect: Effect::Reads,
        properties: || {
            let mut properties = plan_schema();
            properties["files"] =
                flag_schema("Also list every file with its destination. Long for a full card.");
            properties
        },
        required: &["source"],
        run: |arguments, cancel, _| {
            let PlanArguments {
                source,
                files,
                plan,
            } = parse(arguments)?;
            check_plan(&source, &plan)?;
            document(&plan::summary(
                &Store::from_env()?,
                &source,
                plan,
                files,
                cancel,
            )?)
        },
    },
    Tool {
        name: "start_ingest",
        title: "Copy a card",
        description: "\
Copy a camera card to one or more destination folders and verify every copy by reading it back. \
The card is never written to, and existing files are never replaced. Use it once the user has \
agreed to the plan from plan_ingest.

Returns a `job_id` at once. The copy runs in the background, also after this server ends, and can \
take an hour for a large card. Follow it with ingest_status. Running the same ingest again is safe: \
it skips the files that are already there and copies the rest, so that is also how to continue one \
that was cancelled or failed.",
        effect: Effect::Adds,
        properties: || {
            let mut properties = plan_schema();
            properties["eject"] = json!({
                "type": "boolean",
                "description": "Eject the card if every file verifies. Default: the user's setting.",
            });
            properties["no_mhl"] = flag_schema(
                "Do not write ASC MHL manifests, the checksum lists other offload tools read, to \
                 the destinations. Without this the user's setting applies.",
            );
            properties["notify"] =
                flag_schema("Show the user a notification on this Mac when the ingest ends.");
            properties
        },
        required: &["source"],
        run: |arguments, cancel, _| {
            let arguments: IngestArgs = parse(arguments)?;
            check_plan(&arguments.source, &arguments.plan)?;
            document(&ingest::start(&Store::from_env()?, arguments, cancel)?)
        },
    },
    Tool {
        name: "ingest_status",
        title: "Check on a copy",
        description: "\
Show how far ingests are. Use it after start_ingest, with its `job_id`, until the job has ended. \
For a large card, wait a minute or so between calls.

While the job runs, returns it in `jobs`, where `progress` has the `fraction` done from 0 to 1 and \
the seconds left in `eta_secs`. Once it has ended, returns its result in `reports` instead: \
`outcome` is \"verified\" if every file is on every destination and matches the card, \
\"incomplete\" if some files failed, \"cancelled\" or \"failed\". Use ingest_report to see which \
files failed. Without a `job_id`, returns all running ingests in `jobs`, including ones the user \
started.",
        effect: Effect::Reads,
        properties: || json!({"job_id": job_schema("The job to look up. Default: every running one.")}),
        required: &[],
        run: |arguments, _, _| {
            let StatusArguments { job_id } = parse(arguments)?;
            ingest_status(&Store::from_env()?, job_id.as_deref())
        },
    },
    Tool {
        name: "cancel_ingest",
        title: "Stop a copy",
        description: "\
Stop a running ingest. Use it only when the user asks for it. Files that were already copied and \
verified stay on the destinations, and starting the same ingest again continues it.

Returns an empty object. The job ends a moment later, and ingest_status then shows its report with \
the outcome \"cancelled\".",
        effect: Effect::Stops,
        properties: || json!({"job_id": job_schema("The job to stop.")}),
        required: &["job_id"],
        run: |arguments, _, _| {
            let JobArguments { job_id } = parse(arguments)?;
            Ok(jobs::request_cancel(&Store::from_env()?, &job_id)?)
        },
    },
    Tool {
        name: "list_ingests",
        title: "List past copies",
        description: "\
List the ingests that have ended, newest first. Use it to find out when a card was copied, where \
to and with what outcome, or to find a job id for ingest_report or verify_copies.

Returns `reports`, each with `job_id`, `source`, `destinations`, `outcome` and `totals`.",
        effect: Effect::Reads,
        properties: || {
            json!({
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "default": HISTORY_LIMIT,
                    "description": "Return at most this many.",
                },
            })
        },
        required: &[],
        run: |arguments, _, _| {
            let HistoryArguments { limit } = parse(arguments)?;
            document(&Store::from_env()?.history(Some(limit.unwrap_or(HISTORY_LIMIT))))
        },
    },
    Tool {
        name: "ingest_report",
        title: "Read a report",
        description: "\
Read the report of one ingest that has ended. Use it when the outcome was not \"verified\", to see \
which files failed and why.

Returns what ingest_status and list_ingests return for the job, plus `files`. By default `files` \
holds only the files with a failed copy, so it is empty when nothing failed; `totals` counts all \
of them.",
        effect: Effect::Reads,
        properties: || {
            json!({
                "job_id": job_schema("The job to read about."),
                "all_files": flag_schema(
                    "List every file with its hashes and copies. Can be megabytes for a full card.",
                ),
            })
        },
        required: &["job_id"],
        run: |arguments, _, _| {
            let ReportArguments { job_id, all_files } = parse(arguments)?;
            let mut report = reports::find(&Store::from_env()?, &job_id)?;
            if !all_files {
                report.files.retain(|file| {
                    let mut copies = file.copies.iter();
                    copies.any(|copy| copy.status == CopyStatus::Failed)
                });
            }
            document(&report)
        },
    },
    Tool {
        name: "verify_copies",
        title: "Check old copies",
        description: "\
Read files that earlier ingests copied and compare them with the hashes in their reports. Use it \
to find out whether copies are still intact, for example on an old drive. The card is not needed. \
Changes nothing.

It reads every byte, so it can take minutes to hours, and answers only at the end. It sends \
progress to clients that ask for it.

Returns how many copies were `checked` and how many are `ok`, and lists the ones that are \
`missing` or `mismatched` and the destinations that are `unreachable`. All is well when those \
three are empty.",
        effect: Effect::Reads,
        properties: || {
            json!({
                "target": {
                    "type": "string",
                    "description": "A job id, to check every destination of that ingest, or the \
                        absolute path of a destination folder, to check every ingest that went there.",
                },
            })
        },
        required: &["target"],
        run: |arguments, cancel, on_progress| {
            let VerifyArguments { target } = parse(arguments)?;
            verify_copies(&Store::from_env()?, target, cancel, on_progress)
        },
    },
    Tool {
        name: "list_layouts",
        title: "List or check folder layouts",
        description: "\
Show how FrameHarbor can sort files into folders. Use it when the user wants a folder structure \
other than their default, to find a value for `layout` in plan_ingest and start_ingest.

Returns the ready-made `layouts` with an example of each, and the `tokens` a template of your own \
can use. With `check`, returns whether that template is `valid`, with an `example` or the `error`.",
        effect: Effect::Reads,
        properties: || {
            json!({
                "check": {
                    "type": "string",
                    "description": "A template to check, such as `{year}/{date}`.",
                },
            })
        },
        required: &[],
        run: |arguments, _, _| {
            let LayoutArguments { check } = parse(arguments)?;
            match check {
                Some(template) => document(&check_layout(&template)),
                None => document(&list_layouts()),
            }
        },
    },
];

#[derive(Deserialize)]
struct NoArguments {}

#[derive(Deserialize)]
struct ScanArguments {
    source: PathBuf,
    #[serde(default)]
    files: bool,
}

#[derive(Deserialize)]
struct PlanArguments {
    source: PathBuf,
    #[serde(default)]
    files: bool,
    #[serde(flatten)]
    plan: PlanArgs,
}

#[derive(Deserialize)]
struct StatusArguments {
    job_id: Option<String>,
}

#[derive(Deserialize)]
struct JobArguments {
    job_id: String,
}

#[derive(Deserialize)]
struct HistoryArguments {
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct ReportArguments {
    job_id: String,
    #[serde(default)]
    all_files: bool,
}

#[derive(Deserialize)]
struct VerifyArguments {
    target: PathBuf,
}

#[derive(Deserialize)]
struct LayoutArguments {
    check: Option<String>,
}

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// The tools as `tools/list` returns them.
pub fn definitions() -> Vec<Value> {
    TOOLS.iter().map(Tool::definition).collect()
}

impl Tool {
    fn definition(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": {
                "type": "object",
                "properties": (self.properties)(),
                "required": self.required,
                "additionalProperties": false,
            },
            "annotations": {
                "readOnlyHint": self.effect == Effect::Reads,
                "destructiveHint": self.effect == Effect::Stops,
                "idempotentHint": self.effect != Effect::Adds,
                "openWorldHint": false,
            },
        })
    }

    /// Runs the tool and returns the result of `tools/call`. The text is the
    /// same document, for clients that do not read `structuredContent`.
    pub fn call(
        &self,
        mut arguments: Object,
        cancel: &CancelToken,
        on_progress: OnProgress<'_>,
    ) -> Value {
        // Some models write out the optional arguments they do not use.
        arguments.retain(|_, value| !value.is_null());
        let result = self
            .check_names(&arguments)
            .and_then(|()| (self.run)(arguments, cancel, on_progress));
        let is_error = result.is_err();
        let document = result.unwrap_or_else(|failure| match failure {
            Failure::Engine(error) => error_document(&error),
            Failure::Arguments(message) => {
                json!({"error": {"code": "invalid_arguments", "message": message}})
            }
        });
        json!({
            "content": [{"type": "text", "text": document.to_string()}],
            "structuredContent": document,
            "isError": is_error,
        })
    }

    /// Refuses arguments the tool does not have. An ingest that ignored a
    /// misspelt `destinations` would copy to the default folders instead.
    fn check_names(&self, arguments: &Object) -> Result<(), Failure> {
        let known = (self.properties)();
        match arguments.keys().find(|name| known.get(name).is_none()) {
            Some(name) => {
                let message = format!("{} has no argument `{name}`.", self.name);
                Err(Failure::Arguments(message))
            }
            None => Ok(()),
        }
    }
}

fn parse<T: DeserializeOwned>(arguments: Object) -> Result<T, Failure> {
    serde_json::from_value(Value::Object(arguments))
        .map_err(|error| Failure::Arguments(format!("Invalid arguments: {error}.")))
}

fn document(document: &impl Serialize) -> Result<Value, Failure> {
    Ok(serde_json::to_value(document).expect("output is plain data"))
}

fn ingest_status(store: &Store, job: Option<&str>) -> Result<Value, Failure> {
    let mut list = store.running_jobs()?;
    let Some(job) = job else {
        return document(&list);
    };
    list.jobs.retain(|running| running.job_id.as_str() == job);
    if !list.jobs.is_empty() {
        return document(&list);
    }
    match reports::find(store, job) {
        Ok(report) => document(&ReportList {
            reports: vec![report.summary],
        }),
        Err(Error::ReportNotFound(job)) => Err(Error::JobNotFound(job).into()),
        Err(error) => Err(error.into()),
    }
}

fn verify_copies(
    store: &Store,
    target: PathBuf,
    cancel: &CancelToken,
    on_progress: OnProgress<'_>,
) -> Result<Value, Failure> {
    let target = parse_target(target);
    if let VerifyTarget::Folder(folder) = &target {
        require_absolute("target", folder)?;
    }
    document(&verify(store, &target, cancel, &mut |event| {
        if let VerifyEvent::Progress(progress) = event {
            on_progress(progress.fraction);
        }
    })?)
}

fn check_plan(source: &Path, plan: &PlanArgs) -> Result<(), Failure> {
    require_absolute("source", source)?;
    for destination in &plan.destinations {
        require_absolute("destinations", destination)?;
    }
    if plan.only.as_ref().is_some_and(Vec::is_empty) {
        let message = "`only` must name at least one kind. Leave it out to copy everything.";
        return Err(Failure::Arguments(message.to_owned()));
    }
    Ok(())
}

/// The client chooses the current directory, so a relative path would mean
/// something the agent cannot know.
fn require_absolute(argument: &str, path: &Path) -> Result<(), Failure> {
    if path.is_absolute() {
        return Ok(());
    }
    let path = path.display();
    Err(Failure::Arguments(format!(
        "`{argument}` must be an absolute path, not \"{path}\"."
    )))
}

fn source_schema() -> Value {
    json!({
        "type": "string",
        "description": "Absolute path of the card or folder to read, such as `/Volumes/EOS_DIGITAL`.",
    })
}

fn job_schema(description: &str) -> Value {
    json!({
        "type": "string",
        "description": format!("{description} Looks like `20260513-141502-x7k2`."),
    })
}

fn flag_schema(description: &str) -> Value {
    json!({"type": "boolean", "default": false, "description": description})
}

/// The arguments that decide what is copied and where to.
fn plan_schema() -> Value {
    json!({
        "source": source_schema(),
        "destinations": {
            "type": "array",
            "items": {"type": "string"},
            "description": "Absolute paths of the folders to copy to. Every file goes to each of \
                them. Default: the user's saved destinations. If there are none, ask the user.",
        },
        "layout": {
            "type": "string",
            "description": "How to sort files into folders: a preset id or a template such as \
                `{year}/{date}`, see list_layouts. Default: the user's setting.",
        },
        "name": {
            "type": "string",
            "description": "Name of the shoot, for layouts that use `{name}`.",
        },
        "camera": {
            "type": "string",
            "description": "Camera name for layouts that use `{camera}`, instead of the detected one.",
        },
        "only": {
            "type": "array",
            "items": {
                "type": "string",
                "enum": ["raw", "photo", "video", "audio", "sidecar", "other"],
            },
            "minItems": 1,
            "description": "Copy only these kinds of files. Default: everything.",
        },
        "rehash_existing": flag_schema(
            "Compare files that are already on a destination by content, which is slow, instead of \
             by size and time.",
        ),
    })
}
