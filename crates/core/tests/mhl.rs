//! Checks what an ingest writes against the schemas of the ASC MHL standard.
//!
//! The schemas in `ascmhl-xsd` are unchanged copies from
//! <https://github.com/ascmitc/mhl>, folder `xsd`, under the licence next to
//! them.

mod support;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use frameharbor_core::{Outcome, Report};
use support::Desk;

/// Every file in the `ascmhl` folder below a destination, sorted.
fn history(destination: &Path, folder: &str) -> Vec<PathBuf> {
    let entries = fs::read_dir(destination.join(folder).join("ascmhl")).unwrap();
    let mut paths: Vec<PathBuf> = entries.map(|entry| entry.unwrap().path()).collect();
    paths.sort();
    paths
}

/// The combined schema imports the other two from the same folder, so that
/// nothing is loaded from the network.
fn assert_valid(files: &[PathBuf]) {
    let schema = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/ascmhl-xsd/ASCMHLDirectory__combined.xsd"
    );
    let result = Command::new("xmllint")
        .args(["--noout", "--nonet", "--schema", schema])
        .args(files)
        .output();
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            eprintln!("SKIPPED: xmllint is not installed, so nothing was validated");
        }
        result => {
            let output = result.unwrap();
            let messages = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{messages}");
        }
    }
}

fn manifests(report: &Report) -> Vec<&str> {
    let destinations = report.summary.destinations.iter();
    destinations
        .flat_map(|destination| destination.mhl.iter().map(String::as_str))
        .collect()
}

#[test]
fn histories_follow_the_schemas() {
    let mut desk = Desk::with(&[
        ("DCIM/100CANON/IMG_0001.JPG", b"one"),
        ("DCIM/100CANON/R&D <2> \"é\".JPG", b"two"),
        ("DCIM/100CANON/EMPTY.TXT", b""),
        ("line\nbreak.JPG", b"three"),
    ])
    .with_backup()
    .layout("mirror");
    let first = desk.ingest().unwrap();
    assert_eq!(first.summary.outcome, Outcome::Verified);
    desk.add("DCIM/100CANON/IMG_0003.JPG", b"four");
    let second = desk.ingest().unwrap();

    for (report, number) in [(&first, "0001"), (&second, "0002")] {
        let written = manifests(report);
        assert_eq!(written.len(), 2);
        for path in written {
            let start = format!("CARD/ascmhl/{number}_CARD_");
            assert!(path.starts_with(&start), "{path}");
        }
        for destination in &report.summary.destinations {
            assert_eq!(destination.mhl_error, None);
        }
    }
    for destination in ["a", "b"] {
        let files = history(&desk.path(destination), "CARD");
        assert_eq!(files.len(), 3, "{files:?}");
        assert_valid(&files);
    }
}

#[test]
fn a_manifest_holds_the_hashes_of_the_report() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"media-hash-list")]);
    let report = desk.ingest().unwrap();
    assert_eq!(report.files[0].xxh64.as_deref(), Some("584b2ea1974f2b7c"));
    let manifest = fs::read_to_string(desk.path("a").join(manifests(&report)[0])).unwrap();
    assert!(manifest.contains("<xxh64 action=\"original\">584b2ea1974f2b7c</xxh64>"));
    assert!(manifest.contains(">2026-05-10/IMG_0001.JPG</path>"));
}

#[test]
fn existing_files_are_listed_only_when_they_were_read() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    desk.ingest().unwrap();
    let again = desk.ingest().unwrap();
    assert_eq!(again.summary.totals.existing, 1);
    assert_eq!(manifests(&again), [""; 0]);
    assert_eq!(history(&desk.path("a"), "").len(), 2);

    desk.plan.rehash_existing = true;
    let rehashed = desk.ingest().unwrap();
    let manifest = fs::read_to_string(desk.path("a").join(manifests(&rehashed)[0])).unwrap();
    assert!(manifest.contains("<xxh64 action=\"verified\">"));
    assert_valid(&history(&desk.path("a"), ""));
}

#[test]
fn histories_can_be_turned_off() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]);
    desk.options.mhl = false;
    let report = desk.ingest().unwrap();
    assert_eq!(manifests(&report), [""; 0]);
    assert!(!desk.path("a/ascmhl").exists());
}

#[test]
fn a_history_that_cannot_be_written_does_not_undo_the_copy() {
    let mut desk = Desk::with(&[("IMG_0001.JPG", b"one")]).with_backup();
    let folder = desk.path("a/ascmhl");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("ascmhl_chain.xml"), "not XML").unwrap();
    let report = desk.ingest().unwrap();
    assert_eq!(report.summary.outcome, Outcome::Verified);
    let [damaged, fine] = &report.summary.destinations[..] else {
        panic!("{:?}", report.summary.destinations);
    };
    let error = damaged.mhl_error.as_deref().unwrap();
    assert!(error.starts_with("Cannot add to ascmhl: "), "{error}");
    assert_eq!((fine.mhl.len(), &fine.mhl_error), (1, &None));
}
