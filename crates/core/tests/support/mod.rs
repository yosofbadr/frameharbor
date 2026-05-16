// Every test file compiles this module, and none of them uses all of it.
#![allow(dead_code)]

use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use frameharbor_core::{
    CancelToken, IngestEvent, IngestOptions, Layout, PlanOptions, Probe, Report, Result, Step,
    Store, ingest,
};
use tempfile::TempDir;

/// 2026-05-10 12:00 UTC, which is the same date in most time zones.
pub fn noon() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_778_414_400)
}

/// A source, two destinations and a data folder of its own.
pub struct Desk {
    folder: TempDir,
    pub store: Store,
    pub cancel: CancelToken,
    pub plan: PlanOptions,
    pub options: IngestOptions,
    pub events: Vec<IngestEvent>,
}

impl Desk {
    /// A desk whose source holds files with these paths and contents.
    pub fn with(files: &[(&str, &[u8])]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let desk = Self {
            store: Store::at(folder.path().join("home")),
            cancel: CancelToken::new(),
            plan: PlanOptions {
                destinations: vec![folder.path().join("a")],
                ..PlanOptions::default()
            },
            options: IngestOptions::default(),
            events: Vec::new(),
            folder,
        };
        fs::create_dir(desk.source("")).unwrap();
        for (path, content) in files {
            desk.add(path, content);
        }
        desk
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.folder.path().join(relative)
    }

    pub fn source(&self, relative: &str) -> PathBuf {
        self.path("CARD").join(relative)
    }

    pub fn add(&self, path: &str, content: &[u8]) {
        write_at(&self.source(path), content, noon());
    }

    pub fn with_backup(mut self) -> Self {
        self.plan.destinations.push(self.path("b"));
        self
    }

    pub fn layout(mut self, layout: &str) -> Self {
        self.plan.layout = Layout::resolve(layout).unwrap();
        self
    }

    pub fn probe(&mut self, probe: impl Fn(Step<'_>) + Send + Sync + 'static) {
        let probe: Probe = Arc::new(probe);
        self.options.probe = Some(probe);
    }

    /// Runs an ingest under a new job id.
    pub fn ingest(&mut self) -> Result<Report> {
        self.options.job_id = frameharbor_core::JobId::generate();
        self.events.clear();
        let events = &mut self.events;
        ingest(
            &self.store,
            &self.folder.path().join("CARD"),
            &self.plan,
            &self.options,
            &self.cancel,
            &mut |event| events.push(event.clone()),
        )
    }
}

pub fn write_at(path: &Path, content: &[u8], modified: SystemTime) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
    set_modified(path, modified);
}

pub fn set_modified(path: &Path, modified: SystemTime) {
    let file = File::options().write(true).open(path).unwrap();
    file.set_times(FileTimes::new().set_modified(modified))
        .unwrap();
}

/// Every file below a folder as sorted relative paths, except for reports and
/// ASC MHL histories.
pub fn tree(root: &Path) -> Vec<String> {
    fn walk(folder: &Path, root: &Path, paths: &mut Vec<String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, root, paths);
            } else {
                let relative = path.strip_prefix(root).unwrap();
                paths.push(relative.to_str().unwrap().to_owned());
            }
        }
    }
    let mut paths = Vec::new();
    walk(root, root, &mut paths);
    paths.retain(|path| {
        !path
            .split('/')
            .any(|part| part == ".frameharbor" || part == "ascmhl")
    });
    paths.sort();
    paths
}
