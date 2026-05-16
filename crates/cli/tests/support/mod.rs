// Every test file compiles this module, and none of them uses all of it.
#![allow(dead_code)]

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

/// Large enough that a job is still busy with it when a test gets to act.
/// The file is sparse, and a cancelled job writes little of it.
const SLOW_BYTES: u64 = 1_500_000_000;

/// A card, a destination and a data folder in a temporary place.
pub struct Desk {
    _folder: TempDir,
    /// Without symlinks, as the binary sees its current directory.
    root: PathBuf,
}

pub struct Outcome {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Desk {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let desk = Self {
            root: folder.path().canonicalize().unwrap(),
            _folder: folder,
        };
        let photos = desk.card().join("DCIM/100CANON");
        fs::create_dir_all(&photos).unwrap();
        fs::write(photos.join("IMG_0001.JPG"), "photo").unwrap();
        fs::write(photos.join("IMG_0002.CR3"), "raw photo").unwrap();
        desk
    }

    pub fn slow() -> Self {
        let desk = Self::new();
        let video = File::create(desk.card().join("DCIM/100CANON/MVI_0003.MP4"));
        video.unwrap().set_len(SLOW_BYTES).unwrap();
        desk
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    pub fn card(&self) -> PathBuf {
        self.path("CARD")
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_frameharbor"));
        command
            .args(args)
            .current_dir(&self.root)
            .env("FRAMEHARBOR_HOME", self.path("home"))
            .stdin(Stdio::null());
        command
    }

    /// Runs the binary with paths relative to the desk.
    pub fn run(&self, args: &[&str]) -> Outcome {
        self.command(args).output().unwrap().into()
    }

    /// Runs a command that has to succeed and returns its one JSON document.
    pub fn json(&self, args: &[&str]) -> Value {
        let outcome = self.run(&[args, &["--json"]].concat());
        assert_eq!(outcome.code, 0, "{args:?}: {}", outcome.stderr);
        assert_eq!(outcome.stderr, "", "{args:?}");
        outcome.only_line()
    }

    /// Runs a command that has to fail and returns its error object.
    pub fn error(&self, args: &[&str], code: i32) -> Value {
        let outcome = self.run(&[args, &["--json"]].concat());
        assert_eq!(outcome.code, code, "{args:?}: {}", outcome.stderr);
        let mut document = outcome.only_line();
        let error = document["error"].take();
        let message = format!("error: {}\n", error["message"].as_str().unwrap());
        assert_eq!(outcome.stderr, message, "{args:?}");
        error
    }
}

impl From<Output> for Outcome {
    fn from(output: Output) -> Self {
        Self {
            code: output.status.code().unwrap(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }
}

impl Outcome {
    fn only_line(&self) -> Value {
        let [line] = &self.events()[..] else {
            panic!("expected one line of JSON: {}", self.stdout);
        };
        line.clone()
    }

    /// Parses stdout as one JSON value per line.
    pub fn events(&self) -> Vec<Value> {
        let lines = self.stdout.lines();
        lines.map(|l| serde_json::from_str(l).unwrap()).collect()
    }
}

pub fn has_partials(folder: &Path) -> bool {
    fs::read_dir(folder).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        path.is_dir() && has_partials(&path) || path.to_str().unwrap().ends_with(".fhpart")
    })
}
