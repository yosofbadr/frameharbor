mod support;

use std::fs::{self, Permissions};
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use support::{Desk, Outcome, has_partials};

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(30), "{what}");
        sleep(Duration::from_millis(10));
    }
}

fn event_names(events: &[Value]) -> Vec<&str> {
    let names = events.iter().map(|event| event["event"].as_str().unwrap());
    names.collect()
}

#[test]
fn version_states_the_contract() {
    let version = json!({"version": env!("CARGO_PKG_VERSION"), "contract": 1});
    assert_eq!(Desk::new().json(&["version"]), version);
}

#[test]
fn ingest_streams_events_and_leaves_a_report() {
    let desk = Desk::new();
    let ingest = desk.run(&[
        "ingest", "CARD", "--to", "drive", "--to", "backup", "--json",
    ]);
    assert_eq!((ingest.code, ingest.stderr.as_str()), (0, ""));
    let events = ingest.events();
    let names = event_names(&events);
    assert_eq!(names[0], "started");
    assert_eq!(names[names.len() - 2..], ["progress", "finished"]);
    assert_eq!(names.iter().filter(|name| **name == "file").count(), 2);

    let summary = &events.last().unwrap()["report"];
    assert_eq!(summary["outcome"], "verified");
    assert_eq!(summary["totals"]["verified"], 2);
    assert_eq!(
        summary["destinations"][1]["path"],
        desk.path("backup").to_str().unwrap()
    );

    let id = summary["job_id"].as_str().unwrap();
    let mut report = desk.json(&["show", id]);
    assert_eq!(report["files"].as_array_mut().unwrap().len(), 2);
    report.as_object_mut().unwrap().remove("files");
    assert_eq!(&report, summary);
    assert_eq!(&desk.json(&["history"])["reports"], &json!([summary]));

    for target in [id, "backup"] {
        let verify = desk.run(&["verify", target, "--json"]);
        assert_eq!(verify.code, 0);
        let events = verify.events();
        assert_eq!(event_names(&events)[0], "started");
        assert_eq!(events.last().unwrap()["event"], "finished");
    }
}

#[test]
fn problems_found_by_verify_and_ingest_exit_with_1() {
    let desk = Desk::new();
    assert_eq!(desk.run(&["ingest", "CARD", "--to", "drive"]).code, 0);
    let folder = fs::read_dir(desk.path("drive")).unwrap();
    let folder = folder.map(|entry| entry.unwrap().path());
    let mut photos = folder.map(|folder| folder.join("IMG_0001.JPG"));
    let photo = photos.find(|photo| photo.exists());
    fs::remove_file(photo.unwrap()).unwrap();
    let verify = desk.run(&["verify", "drive", "--json"]);
    assert_eq!(verify.code, 1);
    let events = verify.events();
    let missing = &events.last().unwrap()["result"]["missing"];
    assert_eq!(missing.as_array().unwrap().len(), 1);

    // A file where a folder has to go.
    fs::create_dir(desk.path("other")).unwrap();
    fs::write(desk.path("other/Photos"), "").unwrap();
    let ingest = desk.run(&[
        "ingest", "CARD", "--to", "other", "--layout", "{kind}", "--json",
    ]);
    assert_eq!(ingest.code, 1);
    let events = ingest.events();
    assert_eq!(events.last().unwrap()["report"]["outcome"], "incomplete");
}

#[test]
fn plan_shows_the_result_and_touches_nothing() {
    let desk = Desk::new();
    let args = [
        "plan",
        "CARD",
        "--to",
        "drive",
        "--layout",
        "{name}/{camera}",
        "--name",
        "Wedding",
        "--camera",
        "R5",
        "--only",
        "raw",
        "--files",
    ];
    let plan = desk.json(&args);
    assert_eq!(plan["ready"], true);
    assert_eq!(plan["files"], 1);
    assert_eq!(plan["entries"][0]["to"], "Wedding/R5/IMG_0002.CR3");
    assert!(!desk.path("drive").exists());
    assert!(!desk.path("home").exists());
    assert_eq!(desk.json(&args[..12])["entries"], Value::Null);

    let plan = desk.json(&["plan", "CARD"]);
    assert_eq!(plan["ready"], false);
    assert_eq!(plan["problems"][0]["code"], "no_destination");
}

#[test]
fn every_error_has_its_code() {
    let desk = Desk::new();
    let id = "20250101-000000-abcd";
    fs::create_dir(desk.path("locked")).unwrap();
    fs::set_permissions(desk.path("locked"), Permissions::from_mode(0o000)).unwrap();
    let cases: [(&[&str], i32, &str); 9] = [
        (&["scan", "nowhere"], 1, "source_not_found"),
        (&["scan", "locked"], 1, "source_not_readable"),
        (&["ingest", "CARD"], 1, "no_destination"),
        (&["ingest", "CARD", "--to", "CARD/x"], 1, "not_ready"),
        (&["show", id], 1, "report_not_found"),
        (&["verify", "CARD"], 1, "report_not_found"),
        (&["cancel", id], 1, "job_not_found"),
        (&["plan", "CARD", "--layout", "{when}"], 2, "invalid_layout"),
        (&["config", "set", "layout", ""], 2, "invalid_layout"),
    ];
    for (args, code, name) in cases {
        assert_eq!(desk.error(args, code)["code"], name, "{args:?}");
    }
    // The temporary folder cannot be deleted otherwise.
    fs::set_permissions(desk.path("locked"), Permissions::from_mode(0o755)).unwrap();

    let error = desk.error(&["ingest", "CARD", "--to", "CARD/x"], 1);
    assert_eq!(error["problems"][0]["code"], "destination_inside_source");

    fs::create_dir_all(desk.path("home")).unwrap();
    fs::write(desk.path("home/config.json"), "{").unwrap();
    assert_eq!(desk.error(&["config", "show"], 1)["code"], "invalid_config");
}

#[test]
fn an_error_in_a_stream_is_one_line_of_json() {
    let desk = Desk::new();
    for args in [
        ["ingest", "CARD", "--to", "CARD/x"].as_slice(),
        &["verify", "CARD"],
    ] {
        let outcome = desk.run(&[args, &["--json"]].concat());
        assert_eq!(outcome.stdout.lines().count(), 1, "{}", outcome.stdout);
        assert!(outcome.events()[0]["error"]["code"].is_string());
    }
}

#[test]
fn wrong_usage_exits_with_2() {
    let desk = Desk::new();
    let cases: [&[&str]; 4] = [
        &["frobnicate"],
        &["ingest"],
        &["ingest", "CARD", "--only", "pictures"],
        &["config", "set", "eject", "maybe"],
    ];
    for args in cases {
        let outcome = desk.run(args);
        assert_eq!((outcome.code, outcome.stdout.as_str()), (2, ""), "{args:?}");
    }
}

#[test]
fn config_supplies_defaults_that_options_override() {
    let desk = Desk::new();
    let empty = json!({
        "destinations": [], "layout": "{date}", "eject": false, "mhl": true,
    });
    assert_eq!(desk.json(&["config", "show"]), empty);
    desk.json(&["config", "set", "destinations", "drive", "backup"]);
    desk.json(&["config", "set", "layout", "{kind}"]);
    desk.json(&["config", "set", "eject", "true"]);
    let config = desk.json(&["config", "show"]);
    let expected = json!({
        "destinations": [desk.path("drive"), desk.path("backup")],
        "layout": "{kind}",
        "eject": true,
        "mhl": true,
    });
    assert_eq!(config, expected);
    let path = desk.run(&["config", "path"]).stdout;
    let saved = fs::read(path.trim_end()).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&saved).unwrap(), expected);

    assert_eq!(desk.run(&["ingest", "CARD", "--eject=false"]).code, 0);
    assert!(desk.path("backup/Photos/IMG_0001.JPG").exists());
    let args = ["plan", "CARD", "--to", "third", "--layout", "date"];
    let plan = desk.json(&args);
    assert_eq!(plan["destinations"].as_array().unwrap().len(), 1);
    assert_eq!(plan["layout"], "{date}");

    let cleared = desk.json(&["config", "set", "destinations"]);
    assert_eq!(cleared["destinations"], json!([]));
}

#[test]
fn manifests_can_be_turned_off_per_job_and_for_good() {
    let desk = Desk::new();
    let ingest = |drive: &str, options: &[&str]| {
        let outcome = desk.run(&[&["ingest", "CARD", "--to", drive], options].concat());
        assert_eq!(outcome.code, 0, "{}", outcome.stderr);
        outcome.stdout
    };
    let has_manifests = |drive: &str| desk.path(drive).join("ascmhl").exists();
    ingest("on", &[]);
    assert!(has_manifests("on"));
    ingest("off", &["--no-mhl"]);
    assert!(!has_manifests("off"));
    let id = ingest("detached", &["--no-mhl", "--detach"]);
    wait_until("the job ends", || {
        desk.run(&["show", id.trim_end()]).code == 0
    });
    assert!(!has_manifests("detached"));

    let config = desk.json(&["config", "set", "mhl", "false"]);
    assert_eq!(config["mhl"], false);
    ingest("config", &[]);
    assert!(!has_manifests("config"));
}

#[test]
fn a_background_job_can_be_watched_and_cancelled() {
    let desk = Desk::slow();
    let started = desk.json(&["ingest", "CARD", "--to", "drive", "--detach"]);
    let id = started["job_id"].as_str().unwrap();

    let jobs = desk.json(&["status"]);
    assert_eq!(jobs["jobs"][0]["job_id"], id);
    let busy = desk.error(&["ingest", "CARD", "--to", "backup"], 1);
    assert_eq!(busy["code"], "source_busy");

    assert_eq!(desk.json(&["cancel", id]), json!({}));
    wait_until("the job ends", || {
        desk.json(&["status"]) == json!({"jobs": []})
    });
    assert_eq!(desk.json(&["show", id])["outcome"], "cancelled");
    assert!(!has_partials(&desk.path("drive")));
}

#[test]
fn a_background_job_runs_to_its_end() {
    let desk = Desk::new();
    let args = [
        "ingest", "CARD", "--to", "drive", "--detach", "--name", "-a b", "--layout",
    ];
    let started = desk.json(&[&args[..], &["{name}"]].concat());
    let id = started["job_id"].as_str().unwrap();
    wait_until("the job ends", || desk.run(&["show", id]).code == 0);
    assert_eq!(desk.json(&["show", id])["outcome"], "verified");
    assert!(desk.path("drive/-a b/IMG_0001.JPG").exists());

    let refused = desk.error(&["ingest", "nowhere", "--to", "drive", "--detach"], 1);
    assert_eq!(refused["code"], "source_not_found");
}

#[test]
fn an_interrupted_ingest_exits_with_130() {
    for signal in ["-INT", "-TERM"] {
        let desk = Desk::slow();
        let mut child = desk
            .command(&["ingest", "CARD", "--to", "drive", "--json"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut text = String::new();
        stdout.read_line(&mut text).unwrap();
        let kill = Command::new("/bin/kill")
            .args([signal, &child.id().to_string()])
            .status();
        assert!(kill.unwrap().success());
        stdout.read_to_string(&mut text).unwrap();

        let outcome = Outcome {
            stdout: text,
            ..child.wait_with_output().unwrap().into()
        };
        assert_eq!(
            (outcome.code, outcome.stderr.as_str()),
            (130, ""),
            "{signal}"
        );
        let events = outcome.events();
        assert_eq!(events.last().unwrap()["report"]["outcome"], "cancelled");
        assert!(!has_partials(&desk.path("drive")));
    }
}

#[test]
fn an_ingest_outlives_its_reader() {
    let desk = Desk::new();
    let mut child = desk
        .command(&["ingest", "CARD", "--to", "drive", "--json"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    assert_eq!(child.wait().unwrap().code(), Some(0));
    let history = desk.json(&["history"]);
    assert_eq!(history["reports"][0]["outcome"], "verified");
}

#[test]
fn text_is_plain_when_it_is_not_for_a_terminal() {
    let desk = Desk::new();
    let id = desk.json(&["ingest", "CARD", "--to", "drive", "--detach"]);
    let id = id["job_id"].as_str().unwrap();
    wait_until("the job ends", || desk.run(&["show", id]).code == 0);
    let commands: [&[&str]; 11] = [
        &["sources"],
        &["scan", "CARD", "--files"],
        &["plan", "CARD", "--to", "drive", "--files"],
        &["ingest", "CARD", "--to", "drive"],
        &["status"],
        &["history", "--limit", "1"],
        &["show", id],
        &["verify", "drive"],
        &["config", "show"],
        &["layouts"],
        &["version"],
    ];
    for args in commands {
        let outcome = desk.run(args);
        assert_eq!((outcome.code, outcome.stderr.as_str()), (0, ""), "{args:?}");
        assert!(!outcome.stdout.is_empty(), "{args:?}");
        assert!(!outcome.stdout.contains(['\x1b', '\r']), "{args:?}");
    }
}

#[test]
fn layouts_can_be_checked() {
    let desk = Desk::new();
    let good = desk.json(&["layouts", "--check", "{year}/{kind}"]);
    assert_eq!(
        (&good["valid"], &good["error"]),
        (&json!(true), &Value::Null)
    );
    assert!(
        good["example"]
            .as_str()
            .unwrap()
            .ends_with("/Photos/IMG_0001.CR3")
    );
    let bad = desk.json(&["layouts", "--check", "{when}"]);
    assert_eq!(
        (&bad["valid"], &bad["example"]),
        (&json!(false), &Value::Null)
    );
}
