mod support;

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use support::Desk;

const PATIENCE: Duration = Duration::from_secs(30);

/// An MCP client that has `frameharbor mcp` running on a desk.
struct Client {
    child: Child,
    stdin: ChildStdin,
    messages: Receiver<Value>,
    last_id: u64,
}

impl Client {
    fn start(desk: &Desk) -> Self {
        let mut child = desk
            .command(&["mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (sender, messages) = mpsc::channel();
        thread::spawn(move || {
            for line in stdout.lines() {
                let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
                assert_eq!(message["jsonrpc"], "2.0");
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        Self {
            stdin: child.stdin.take().unwrap(),
            child,
            messages,
            last_id: 0,
        }
    }

    /// Starts a server and opens the session the way clients did up to 2025.
    fn connect(desk: &Desk) -> Self {
        let mut client = Self::start(desk);
        client.result("initialize", initialize("2025-11-25"));
        client.notify("notifications/initialized", json!({}));
        client
    }

    fn send_line(&mut self, line: &str) {
        writeln!(self.stdin, "{line}").unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        let message = json!({"jsonrpc": "2.0", "method": method, "params": params});
        self.send_line(&message.to_string());
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.last_id += 1;
        let id = self.last_id;
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send_line(&message.to_string());
        id
    }

    fn receive(&self) -> Value {
        self.messages.recv_timeout(PATIENCE).unwrap()
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, params);
        let response = self.receive();
        assert_eq!(response["id"], id, "{response}");
        response
    }

    fn result(&mut self, method: &str, params: Value) -> Value {
        let mut response = self.request(method, params);
        assert!(response.get("error").is_none(), "{response}");
        response["result"].take()
    }

    fn error_code(&mut self, method: &str, params: Value) -> i64 {
        let response = self.request(method, params);
        assert!(response.get("result").is_none(), "{response}");
        response["error"]["code"].as_i64().unwrap()
    }

    /// Calls a tool that has to succeed and returns its document.
    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let result = self.result("tools/call", json!({"name": tool, "arguments": arguments}));
        assert_eq!(result["isError"], false, "{tool}: {result}");
        document(&result)
    }

    /// Calls a tool that has to fail and returns its error object.
    fn failure(&mut self, tool: &str, arguments: Value) -> Value {
        let result = self.result("tools/call", json!({"name": tool, "arguments": arguments}));
        assert_eq!(result["isError"], true, "{tool}: {result}");
        document(&result)["error"].take()
    }

    /// Follows a job until its report is there.
    fn wait_for(&mut self, job: &Value) -> Value {
        loop {
            let mut status = self.call("ingest_status", json!({"job_id": job}));
            if let Some(reports) = status.get_mut("reports") {
                assert_eq!(reports.as_array().unwrap().len(), 1);
                return reports[0].take();
            }
            assert_eq!(&status["jobs"][0]["job_id"], job);
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Closes stdin and returns what the server still had to say.
    fn close(mut self) -> Vec<Value> {
        drop(self.stdin);
        let rest = self.messages.iter().collect();
        assert_eq!(self.child.wait().unwrap().code(), Some(0));
        let mut stderr = String::new();
        let mut pipe = self.child.stderr.take().unwrap();
        pipe.read_to_string(&mut stderr).unwrap();
        assert_eq!(stderr, "");
        rest
    }
}

fn initialize(version: &str) -> Value {
    json!({
        "protocolVersion": version,
        "capabilities": {},
        "clientInfo": {"name": "test", "version": "1"},
    })
}

/// Adds what every request carries since 2026-07-28.
fn modern(mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    params
}

/// The structured content of a tool result, which the text has to repeat.
fn document(result: &Value) -> Value {
    let [content] = &result["content"].as_array().unwrap()[..] else {
        panic!("expected one piece of content: {result}");
    };
    assert_eq!(content["type"], "text");
    let text: Value = serde_json::from_str(content["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, result["structuredContent"]);
    text
}

/// Free space changes from one moment to the next.
fn without_space(mut document: Value) -> Value {
    document["source"]["free_bytes"].take();
    if let Some(destinations) = document.get_mut("destinations") {
        for destination in destinations.as_array_mut().unwrap() {
            destination["free_bytes"].take();
        }
    }
    document
}

#[test]
fn initialize_opens_a_session() {
    let desk = Desk::new();
    let mut client = Client::start(&desk);
    assert_eq!(client.result("ping", json!({})), json!({}));
    assert_eq!(client.error_code("tools/list", json!({})), -32602);

    let session = client.result("initialize", initialize("2025-06-18"));
    assert_eq!(session["protocolVersion"], "2025-06-18");
    assert_eq!(session["capabilities"], json!({"tools": {}}));
    assert_eq!(session["serverInfo"]["name"], "frameharbor");
    client.notify("notifications/initialized", json!({}));
    client.notify("notifications/not_a_thing", json!({}));

    let list = client.result("tools/list", json!({}));
    assert_eq!(list.as_object().unwrap().len(), 1, "{list}");
    assert_eq!(client.close(), Vec::<Value>::new());
}

#[test]
fn requests_that_name_their_version_need_no_session() {
    let desk = Desk::new();
    let mut client = Client::start(&desk);
    let server = client.result("server/discover", modern(json!({})));
    assert_eq!(server["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(server["capabilities"], json!({"tools": {}}));

    let list = client.result("tools/list", modern(json!({})));
    assert_eq!(list["cacheScope"], "public");
    assert!(list["ttlMs"].is_u64());
    let call = json!({"name": "list_layouts", "arguments": {}});
    let call = client.result("tools/call", modern(call));
    assert_eq!(document(&call), desk.json(&["layouts"]));
    for result in [server, list, call] {
        assert_eq!(result["resultType"], "complete");
        let info = &result["_meta"]["io.modelcontextprotocol/serverInfo"];
        assert_eq!(info["name"], "frameharbor");
    }
    assert_eq!(client.error_code("ping", modern(json!({}))), -32601);

    let mut future = modern(json!({}));
    future["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2099-01-01");
    let error = client.request("tools/list", future)["error"].take();
    assert_eq!(error["code"], -32022);
    let versions = json!({"supported": ["2026-07-28"], "requested": "2099-01-01"});
    assert_eq!(error["data"], versions);
}

#[test]
fn tools_explain_themselves() {
    let desk = Desk::new();
    let mut list = Client::connect(&desk).result("tools/list", json!({}));
    let tools: Vec<Value> = serde_json::from_value(list["tools"].take()).unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "list_sources",
            "scan_card",
            "plan_ingest",
            "start_ingest",
            "ingest_status",
            "cancel_ingest",
            "list_ingests",
            "ingest_report",
            "verify_copies",
            "list_layouts",
        ]
    );
    for tool in &tools {
        let name = tool["name"].as_str().unwrap();
        assert!(tool["description"].is_string(), "{name}");
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        for (property, schema) in schema["properties"].as_object().unwrap() {
            assert!(schema["description"].is_string(), "{name} {property}");
        }
        for required in schema["required"].as_array().unwrap() {
            let property = &schema["properties"][required.as_str().unwrap()];
            assert!(property.is_object(), "{name} {required}");
        }
        let annotations = &tool["annotations"];
        let writes = ["start_ingest", "cancel_ingest"].contains(&name);
        assert_eq!(annotations["readOnlyHint"], !writes, "{name}");
        assert_eq!(annotations["destructiveHint"], name == "cancel_ingest");
    }
    let promise = "The card is never written to, and existing files are never replaced.";
    let ingest = tools[3]["description"].as_str().unwrap();
    assert!(ingest.contains(promise), "{ingest}");
}

#[test]
fn tools_return_the_documents_the_commands_print() {
    let desk = Desk::new();
    let (card, drive) = (desk.card(), desk.path("drive"));
    let mut client = Client::connect(&desk);
    assert!(client.call("list_sources", json!({}))["sources"].is_array());

    let scan = client.call("scan_card", json!({"source": card}));
    assert_eq!(
        without_space(scan),
        without_space(desk.json(&["scan", "CARD"]))
    );
    let scan = client.call("scan_card", json!({"source": card, "files": true}));
    assert_eq!(
        without_space(scan),
        without_space(desk.json(&["scan", "CARD", "--files"]))
    );

    let plan = client.call(
        "plan_ingest",
        json!({
            "source": card,
            "destinations": [drive],
            "layout": "{name}/{date}",
            "name": "Wedding",
            "camera": null,
            "only": ["raw"],
        }),
    );
    let same = desk.json(&[
        "plan",
        "CARD",
        "--to",
        drive.to_str().unwrap(),
        "--layout={name}/{date}",
        "--name=Wedding",
        "--only=raw",
    ]);
    assert_eq!(without_space(plan), without_space(same));

    assert_eq!(client.call("ingest_status", json!({})), json!({"jobs": []}));
    assert_eq!(
        client.call("list_layouts", json!({})),
        desk.json(&["layouts"])
    );
    for template in ["{year}", "{yaer}"] {
        let check = client.call("list_layouts", json!({"check": template}));
        assert_eq!(check, desk.json(&["layouts", "--check", template]));
    }
}

#[test]
fn an_ingest_can_be_started_followed_and_checked() {
    let desk = Desk::new();
    let mut client = Client::connect(&desk);
    let destinations = [desk.path("drive"), desk.path("backup")];
    let started = client.call(
        "start_ingest",
        json!({"source": desk.card(), "destinations": destinations}),
    );
    let job = &started["job_id"];
    let id = job.as_str().unwrap();
    let summary = client.wait_for(job);
    assert_eq!(summary["outcome"], "verified");
    assert_eq!(summary["totals"]["verified"], 2);

    let history = client.call("list_ingests", json!({}));
    assert_eq!(history, json!({"reports": [summary]}));
    assert_eq!(history, desk.json(&["history"]));

    let whole = client.call("ingest_report", json!({"job_id": job, "all_files": true}));
    assert_eq!(whole, desk.json(&["show", id]));
    let mut report = client.call("ingest_report", json!({"job_id": job}));
    assert_eq!(report["files"].take(), json!([]));
    assert_eq!(report["totals"], whole["totals"]);

    for target in [job, &json!(desk.path("backup"))] {
        let verify = json!({
            "name": "verify_copies",
            "arguments": {"target": target},
            "_meta": {"progressToken": "verify"},
        });
        let call = client.send("tools/call", verify);
        let mut shown = -1.0;
        let result = loop {
            let mut message = client.receive();
            if message["id"] == call {
                break message["result"].take();
            }
            assert_eq!(message["method"], "notifications/progress");
            let params = &message["params"];
            assert_eq!(params["progressToken"], "verify");
            let progress = params["progress"].as_f64().unwrap();
            assert!(progress > shown, "{progress} after {shown}");
            shown = progress;
        };
        assert_eq!(shown, 1.0);
        let copies = if target == job { 4 } else { 2 };
        let result = document(&result);
        assert_eq!(
            (&result["checked"], &result["ok"]),
            (&json!(copies), &json!(copies))
        );
        assert_eq!(result["missing"], json!([]));
    }
}

#[test]
fn a_report_shows_the_files_that_failed() {
    let desk = Desk::new();
    let video = desk.card().join("DCIM/100CANON/MVI_0003.MP4");
    fs::write(video, "video").unwrap();
    // A file where the folder for videos has to go.
    fs::create_dir(desk.path("drive")).unwrap();
    fs::write(desk.path("drive/Video"), "").unwrap();
    let mut client = Client::connect(&desk);
    let started = client.call(
        "start_ingest",
        json!({
            "source": desk.card(),
            "destinations": [desk.path("drive")],
            "layout": "{kind}",
        }),
    );
    let job = json!({"job_id": started["job_id"]});
    let summary = client.wait_for(&job["job_id"]);
    assert_eq!(summary["outcome"], "incomplete");
    assert_eq!(summary["totals"]["verified"], 2);

    let report = client.call("ingest_report", job);
    let [file] = &report["files"].as_array().unwrap()[..] else {
        panic!("expected only the video: {report}");
    };
    assert_eq!(file["path"], "DCIM/100CANON/MVI_0003.MP4");
    assert_eq!(file["copies"][0]["status"], "failed");
}

#[test]
fn a_running_ingest_can_be_cancelled_and_outlives_the_server() {
    let desk = Desk::slow();
    let ingest = json!({"source": desk.card(), "destinations": [desk.path("drive")]});
    let mut client = Client::connect(&desk);
    let started = client.call("start_ingest", ingest.clone());
    let job = json!({"job_id": started["job_id"]});
    let error = client.failure("start_ingest", ingest);
    assert_eq!(error["code"], "source_busy");
    assert_eq!(client.close(), Vec::<Value>::new());

    let mut client = Client::connect(&desk);
    let running = client.call("ingest_status", job.clone());
    assert!(running["jobs"][0]["progress"]["fraction"].is_number());
    assert_eq!(client.call("cancel_ingest", job.clone()), json!({}));
    let summary = client.wait_for(&job["job_id"]);
    assert_eq!(summary["outcome"], "cancelled");
    let error = client.failure("cancel_ingest", job);
    assert_eq!(error["code"], "job_not_found");
}

#[test]
fn a_failed_call_is_a_result_with_the_error_of_the_command() {
    let desk = Desk::new();
    let mut client = Client::connect(&desk);
    let error = client.failure("scan_card", json!({"source": desk.path("nowhere")}));
    let nowhere = desk.path("nowhere");
    assert_eq!(error, desk.error(&["scan", nowhere.to_str().unwrap()], 1));
    let error = client.failure("start_ingest", json!({"source": desk.card()}));
    assert_eq!(error["code"], "no_destination");
    for (tool, code) in [
        ("ingest_status", "job_not_found"),
        ("cancel_ingest", "job_not_found"),
        ("ingest_report", "report_not_found"),
    ] {
        let error = client.failure(tool, json!({"job_id": "20260101-000000-aaaa"}));
        assert_eq!(error["code"], code, "{tool}");
    }
}

#[test]
fn wrong_arguments_never_start_an_ingest() {
    let desk = Desk::new();
    fs::create_dir(desk.path("default")).unwrap();
    desk.run(&["config", "set", "destinations", "default"]);
    let mut client = Client::connect(&desk);
    let card = desk.card();
    for arguments in [
        json!({}),
        json!({"source": "CARD"}),
        json!({"source": card, "destination": "/tmp"}),
        json!({"source": card, "destinations": "drive"}),
        json!({"source": card, "destinations": ["drive"]}),
        json!({"source": card, "only": ["photos"]}),
        json!({"source": card, "only": []}),
        json!({"source": card, "detach": true}),
    ] {
        let error = client.failure("start_ingest", arguments.clone());
        assert_eq!(error["code"], "invalid_arguments", "{arguments}");
    }
    let error = client.failure("verify_copies", json!({"target": "default"}));
    assert_eq!(error["code"], "invalid_arguments");
    assert_eq!(
        client.call("list_ingests", json!({})),
        json!({"reports": []})
    );
}

#[test]
fn broken_messages_get_an_error_and_the_server_carries_on() {
    let desk = Desk::new();
    let mut client = Client::connect(&desk);
    for (line, code) in [("{not json", -32700), ("[]", -32600)] {
        client.send_line(line);
        let error = client.receive();
        assert_eq!(error["error"]["code"], code, "{line}");
        assert!(error.get("id").is_none(), "{error}");
    }
    client.send_line("");
    assert_eq!(client.error_code("resources/list", json!({})), -32601);
    for params in [
        json!({}),
        json!({"name": "format_card"}),
        json!({"name": "list_sources", "arguments": []}),
    ] {
        assert_eq!(client.error_code("tools/call", params), -32602);
    }
    assert_eq!(client.result("ping", json!({})), json!({}));
}

#[test]
fn a_cancelled_call_stops_and_gets_no_answer() {
    let desk = Desk::slow();
    let copy = desk.path("drive/CARD/DCIM/100CANON");
    fs::create_dir_all(&copy).unwrap();
    let video = desk.card().join("DCIM/100CANON/MVI_0003.MP4");
    let copied = File::create(copy.join("MVI_0003.MP4")).unwrap();
    copied.set_len(video.metadata().unwrap().len()).unwrap();

    let mut client = Client::connect(&desk);
    let plan = json!({
        "source": desk.card(),
        "destinations": [desk.path("drive")],
        "layout": "mirror",
        "rehash_existing": true,
    });
    let call = client.send(
        "tools/call",
        json!({"name": "plan_ingest", "arguments": plan}),
    );
    assert_eq!(client.result("ping", json!({})), json!({}));
    client.notify("notifications/cancelled", json!({"requestId": call}));
    client.notify("notifications/cancelled", json!({"requestId": "unknown"}));
    assert_eq!(client.result("ping", json!({})), json!({}));
    assert_eq!(client.close(), Vec::<Value>::new());
}
