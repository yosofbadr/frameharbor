//! The fixtures are the contract between the engine, the app and the Raycast
//! extension. Reading one into its type and writing it again must give back
//! the same JSON: a field that is unknown, missing or formatted differently
//! breaks that.

use std::fmt::Debug;
use std::fs;
use std::path::PathBuf;

use frameharbor_core::{
    Config, IngestEvent, JobList, LayoutList, PlanSummary, Problem, Report, ReportList,
    ScanSummary, SourceList, VerifyEvent, list_layouts,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn assert_round_trip<T: DeserializeOwned + Serialize + Debug>(json: &str) -> T {
    let expected: Value = serde_json::from_str(json).unwrap();
    let typed: T = serde_json::from_str(json).unwrap();
    assert_eq!(serde_json::to_value(&typed).unwrap(), expected);
    typed
}

#[test]
fn documents_match_their_types() {
    assert_round_trip::<SourceList>(&fixture("sources.json"));
    assert_round_trip::<ScanSummary>(&fixture("scan.json"));
    assert_round_trip::<PlanSummary>(&fixture("plan.json"));
    assert_round_trip::<Report>(&fixture("report.json"));
    assert_round_trip::<ReportList>(&fixture("history.json"));
    assert_round_trip::<JobList>(&fixture("status.json"));
    assert_round_trip::<Config>(&fixture("config.json"));
}

/// Reports stay on drives for years, so older ones have to stay readable.
#[test]
fn reports_from_before_a_field_existed_still_load() {
    let mut old: Value = serde_json::from_str(&fixture("report.json")).unwrap();
    old.as_object_mut().unwrap().remove("added_files");
    for (list, fields) in [
        ("destinations", ["mhl", "mhl_error"].as_slice()),
        ("files", &["xxh64"]),
    ] {
        for entry in old[list].as_array_mut().unwrap() {
            for field in fields {
                assert!(entry.as_object_mut().unwrap().remove(*field).is_some());
            }
        }
    }
    let report: Report = serde_json::from_value(old).unwrap();
    assert_eq!(report.summary.added_files, None);
    assert_eq!(report.summary.destinations[0].mhl, [""; 0]);
    assert_eq!(report.files[0].xxh64, None);
}

#[test]
fn event_streams_match_their_types() {
    let events: Vec<IngestEvent> = fixture("ingest.ndjson")
        .lines()
        .map(assert_round_trip)
        .collect();
    assert!(matches!(events.first(), Some(IngestEvent::Started { .. })));
    assert!(matches!(events.last(), Some(IngestEvent::Finished { .. })));

    let events: Vec<VerifyEvent> = fixture("verify.ndjson")
        .lines()
        .map(assert_round_trip)
        .collect();
    assert!(matches!(events.last(), Some(VerifyEvent::Finished { .. })));
}

#[test]
fn error_problems_match_their_type() {
    let error: Value = serde_json::from_str(&fixture("error.json")).unwrap();
    assert_round_trip::<Vec<Problem>>(&error["error"]["problems"].to_string());
}

#[test]
fn layouts_are_exactly_the_documented_ones() {
    let documented: LayoutList = assert_round_trip(&fixture("layouts.json"));
    assert_eq!(list_layouts(), documented);
}
