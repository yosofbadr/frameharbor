//! Runs against real volumes made from disk images:
//! `cargo test -p frameharbor-cli --test volumes -- --ignored --test-threads=1`

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use support::{Desk, Outcome, has_partials};

const CARD: &str = "FH_MHL";

fn run(program: &str, args: &[&str]) -> Outcome {
    let output = Command::new(program).args(args).output().unwrap();
    Outcome::from(output)
}

fn make_card(args: &[&str]) -> Outcome {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/make-card.swift");
    run("swift", &[&[script], args].concat())
}

/// A camera card in `/Volumes`, ejected at the end of the test.
struct Card(PathBuf);

impl Card {
    fn insert() -> Self {
        let made = make_card(&["--name", CARD, "--photos", "6", "--clips", "0"]);
        assert_eq!(made.code, 0, "{}", made.stderr);
        Self(PathBuf::from(made.stdout.trim_end()))
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        make_card(&["--eject", CARD]);
    }
}

/// An empty disk image, mounted inside the desk.
struct Drive(PathBuf);

impl Drive {
    fn mount(desk: &Desk, filesystem: &str, size: &str) -> Self {
        let image = desk.path("drive.dmg");
        let mount_point = desk.path("drive");
        fs::create_dir_all(&mount_point).unwrap();
        let (image, path) = (image.to_str().unwrap(), mount_point.to_str().unwrap());
        let create = [
            "create", "-ov", "-size", size, "-fs", filesystem, "-volname", "DRIVE", image,
        ];
        let attach = ["attach", image, "-nobrowse", "-mountpoint", path];
        for args in [&create[..], &attach] {
            let done = run("/usr/bin/hdiutil", args);
            assert_eq!(done.code, 0, "{}", done.stderr);
        }
        Self(mount_point)
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        run(
            "/usr/bin/hdiutil",
            &["detach", "-force", self.0.to_str().unwrap()],
        );
    }
}

fn ingest(desk: &Desk, card: &Card, options: &[&str]) -> Value {
    let source = card.0.to_str().unwrap();
    let outcome = desk.run(&[&["ingest", source, "--json"], options].concat());
    assert_eq!(outcome.code, 0, "{}{}", outcome.stdout, outcome.stderr);
    outcome.events().last().unwrap()["report"].clone()
}

fn last_ingest(desk: &Desk) -> Value {
    let sources = desk.json(&["sources"]);
    let mut sources = sources["sources"].as_array().unwrap().iter();
    let card = sources.find(|source| source["name"] == CARD).unwrap();
    card["last_ingest"].clone()
}

fn find(folder: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(folder).unwrap().find_map(|entry| {
        let path = entry.unwrap().path();
        if path.is_dir() {
            find(&path, name)
        } else {
            path.ends_with(name).then_some(path)
        }
    })
}

#[test]
#[ignore = "mounts disk images"]
fn a_card_goes_to_drives_without_exclusive_rename() {
    let card = Card::insert();
    for filesystem in ["ExFAT", "MS-DOS FAT32"] {
        let desk = Desk::new();
        let drive = Drive::mount(&desk, filesystem, "250m");
        let to = ["--to", "drive", "--to", "backup"];

        let first = ingest(&desk, &card, &to);
        assert_eq!(first["source"]["is_card"], true);
        assert_eq!(first["source"]["filesystem"], "exfat");
        let files = first["totals"]["files"].as_u64().unwrap();
        assert_eq!(first["totals"]["verified"], files);
        assert!(!has_partials(&drive.0), "{filesystem}");
        assert_eq!(desk.run(&["verify", "drive"]).code, 0);
        for (destination, folder) in [(0, "drive"), (1, "backup")] {
            let destination = &first["destinations"][destination];
            assert_eq!(destination["mhl_error"], Value::Null, "{filesystem}");
            let manifest = destination["mhl"][0].as_str().unwrap();
            let text = fs::read_to_string(desk.path(folder).join(manifest)).unwrap();
            assert_eq!(text.matches("<hash>").count() as u64, files);
        }
        assert!(drive.0.join("ascmhl/ascmhl_chain.xml").exists());

        let second = ingest(&desk, &card, &to);
        assert_eq!(second["totals"]["existing"], files, "{filesystem}");
        assert_eq!(second["destinations"][0]["mhl"], json!([]));
        assert_eq!(last_ingest(&desk)["job_id"], second["job_id"]);

        let photo = find(&drive.0, "IMG_0001.JPG").unwrap();
        fs::write(&photo, "someone else's").unwrap();
        let third = ingest(&desk, &card, &to);
        let manifest = third["destinations"][0]["mhl"][0].as_str().unwrap();
        assert!(manifest.starts_with("ascmhl/0002_drive_"), "{manifest}");
        assert_eq!(fs::read(&photo).unwrap(), b"someone else's");
        assert!(photo.with_file_name("IMG_0001-2.JPG").exists());
        assert!(!has_partials(&drive.0), "{filesystem}");
    }
}

#[test]
#[ignore = "mounts disk images"]
fn a_drive_that_is_too_small_is_refused() {
    let card = Card::insert();
    let desk = Desk::new();
    let drive = Drive::mount(&desk, "ExFAT", "10m");
    let error = desk.error(&["ingest", card.0.to_str().unwrap(), "--to", "drive"], 1);
    assert_eq!(error["code"], "not_ready");
    assert_eq!(error["problems"][0]["code"], "not_enough_space");
    assert_eq!(find(&drive.0, "IMG_0001.JPG"), None);
}

#[test]
#[ignore = "mounts disk images"]
fn a_verified_card_is_ejected() {
    let card = Card::insert();
    let desk = Desk::new();
    let report = ingest(&desk, &card, &["--to", "drive", "--eject"]);
    assert_eq!(report["ejected"], true);
    assert!(!card.0.exists());
    let saved = desk.json(&["show", report["job_id"].as_str().unwrap()]);
    assert_eq!(saved["ejected"], true);

    drop(card);
    let _card = Card::insert();
    assert_eq!(last_ingest(&desk)["job_id"], report["job_id"]);
}
