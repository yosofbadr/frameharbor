//! `frameharbor mcp`: the commands as tools for AI agents, over the stdio
//! transport of the Model Context Protocol. One JSON-RPC message per line, and
//! nothing else on stdout.

mod protocol;
mod tools;

use std::collections::HashMap;
use std::io::{self, BufRead};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, Scope};
use std::time::{Duration, Instant};

use frameharbor_core::CancelToken;
use serde_json::{Value, json};

use crate::output::print;
use protocol::{Era, Message, Object, Request, RpcError};
use tools::Tool;

/// The engine reports progress far more often than an agent can use it.
const PROGRESS_INTERVAL: Duration = Duration::from_secs(1);

/// What a client may tell its model about the tools as a whole.
const INSTRUCTIONS: &str = "\
FrameHarbor copies a camera card to one or more drives, verifies every copy and keeps a report. \
It never writes to the card and never replaces a file on a drive.

The usual order is list_sources, plan_ingest, start_ingest, then ingest_status until the job has \
ended. Where the files go is the user's decision: show them the plan before you start.

Only the outcome \"verified\" means that every file is on every destination and matches the card. \
Erasing the card is always for the user to do. If a report's added_files is above zero, the camera \
wrote new files during the copy: ingest again.

Paths are absolute, sizes are bytes and times are RFC 3339.";

/// Answers messages until the client closes stdin.
pub fn serve() {
    let calls = Calls::default();
    let mut opened = false;
    thread::scope(|scope| {
        for line in io::stdin().lock().split(b'\n') {
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    eprintln!("error: Cannot read from the client: {error}");
                    break;
                }
            };
            if line.trim_ascii().is_empty() {
                continue;
            }
            match Message::parse(&line) {
                Ok(Message::Request(request)) => {
                    let id = request.id.clone();
                    if let Err(error) = answer(request, &mut opened, &calls, scope) {
                        send(&protocol::error_response(&(Some(id), error)));
                    }
                }
                Ok(Message::Cancelled(id)) => calls.drop_one(&id),
                Ok(Message::Ignored) => {}
                Err(rejection) => send(&protocol::error_response(&rejection)),
            }
        }
        // Lets the scope end soon. Ingests run in processes of their own and
        // carry on.
        calls.stop_all();
    });
}

fn answer<'scope>(
    request: Request,
    opened: &mut bool,
    calls: &'scope Calls,
    scope: &'scope Scope<'scope, '_>,
) -> Result<(), RpcError> {
    let result = match request.method.as_str() {
        "initialize" => {
            let result = protocol::initialize(&request.params, INSTRUCTIONS)?;
            *opened = true;
            result
        }
        // Allowed before `initialize`, and gone from the newest revision.
        "ping" if request.era(true)? == Era::Legacy => json!({}),
        method => {
            let era = request.era(*opened)?;
            match method {
                "server/discover" if era == Era::Modern => {
                    era.lasting_result(protocol::discover(INSTRUCTIONS))
                }
                "tools/list" => era.lasting_result(json!({"tools": tools::definitions()})),
                "tools/call" => {
                    let (tool, arguments) = requested_tool(&request.params)?;
                    let cancel = calls.add(&request.id);
                    // The loop has to stay free to read a cancellation.
                    scope.spawn(move || calls.run(&request, era, tool, arguments, &cancel));
                    return Ok(());
                }
                _ => return Err(RpcError::method_not_found(method)),
            }
        }
    };
    send(&protocol::response(&request.id, &result));
    Ok(())
}

fn requested_tool(params: &Object) -> Result<(&'static Tool, Object), RpcError> {
    let Some(Value::String(name)) = params.get("name") else {
        return Err(RpcError::invalid_params("`name` must be a string"));
    };
    let tool = tools::find(name)
        .ok_or_else(|| RpcError::invalid_params(format!("Unknown tool: {name}")))?;
    match params.get("arguments") {
        None => Ok((tool, Object::new())),
        Some(Value::Object(arguments)) => Ok((tool, arguments.clone())),
        Some(_) => Err(RpcError::invalid_params("`arguments` must be an object")),
    }
}

/// The tool calls that have not been answered, by request id.
#[derive(Default)]
struct Calls(Mutex<HashMap<String, CancelToken>>);

impl Calls {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, CancelToken>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, id: &Value) -> CancelToken {
        let cancel = CancelToken::new();
        self.lock().insert(id.to_string(), cancel.clone());
        cancel
    }

    /// Stops a call that the client cancelled. It must get no answer.
    fn drop_one(&self, id: &Value) {
        if let Some(cancel) = self.lock().remove(&id.to_string()) {
            cancel.cancel();
        }
    }

    fn stop_all(&self) {
        self.lock().values().for_each(CancelToken::cancel);
    }

    fn run(
        &self,
        request: &Request,
        era: Era,
        tool: &Tool,
        arguments: Object,
        cancel: &CancelToken,
    ) {
        let mut progress = request.progress_token().map(ProgressReporter::new);
        let result = tool.call(arguments, cancel, &mut |fraction| {
            if let Some(progress) = &mut progress
                && !cancel.is_cancelled()
            {
                progress.report(fraction);
            }
        });
        if self.lock().remove(&request.id.to_string()).is_some() {
            send(&protocol::response(&request.id, &era.result(result)));
        }
    }
}

/// Sends progress at a pace a client can use, and only when it has grown.
struct ProgressReporter {
    token: Value,
    last: Option<(Instant, f64)>,
}

impl ProgressReporter {
    fn new(token: Value) -> Self {
        Self { token, last: None }
    }

    fn report(&mut self, fraction: f64) {
        let is_due = self.last.is_none_or(|(sent, shown)| {
            fraction > shown && (fraction >= 1.0 || sent.elapsed() >= PROGRESS_INTERVAL)
        });
        if is_due {
            self.last = Some((Instant::now(), fraction));
            send(&protocol::progress(&self.token, fraction));
        }
    }
}

fn send(message: &Value) {
    print(&format!("{message}\n"));
}
