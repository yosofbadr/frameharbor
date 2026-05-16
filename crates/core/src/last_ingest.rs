//! Finds the last ingest of each volume without reading every report again.
//!
//! A report holds one entry per file and can be megabytes long. What matters
//! here is a few words per report, so those are kept in one small file. Each
//! call lists the reports folder and reads only reports that are new or have
//! changed since. The file is a cache: deleting it costs one slow call.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::disk::replace_file;
use crate::job::JobId;
use crate::report::Outcome;
use crate::source::Source;
use crate::store::{Store, read_json, to_json};
use crate::time::LocalTime;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastIngest {
    pub job_id: JobId,
    pub finished_at: LocalTime,
    pub outcome: Outcome,
}

/// One entry per report in the data folder.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct IngestIndex {
    reports: HashMap<JobId, Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    /// When the report was written. Ejecting a card rewrites its report.
    modified: SystemTime,
    /// `None` for reports of folders and for files that do not parse, so that
    /// they are not read again either.
    volume: Option<VolumeIngest>,
}

#[derive(Serialize, Deserialize)]
struct VolumeIngest {
    name: String,
    total_bytes: u64,
    finished_at: LocalTime,
    outcome: Outcome,
}

/// The part of a report that the index is made from.
#[derive(Deserialize)]
struct Summary {
    source: Source,
    finished_at: LocalTime,
    outcome: Outcome,
}

impl IngestIndex {
    pub fn load(store: &Store) -> Self {
        let path = index_path(store);
        let mut known = read_json::<Self>(&path).unwrap_or_default().reports;
        let known_count = known.len();
        let mut is_stale = false;
        let mut reports = HashMap::new();
        for id in store.report_ids() {
            let report = store.report_path(&id);
            let Ok(modified) = fs::metadata(&report).and_then(|metadata| metadata.modified())
            else {
                continue;
            };
            let entry = match known.remove(&id) {
                Some(entry) if entry.modified == modified => entry,
                _ => {
                    is_stale = true;
                    Entry {
                        modified,
                        volume: read_json(&report).and_then(VolumeIngest::from_summary),
                    }
                }
            };
            reports.insert(id, entry);
        }
        is_stale |= reports.len() != known_count;
        let index = Self { reports };
        if is_stale {
            // Without the file the next call is slower, and still right.
            let _ = replace_file(&path, &to_json(&index));
        }
        index
    }

    /// The newest ingest from a volume with the same name and size.
    ///
    /// Both survive ejecting the card and putting it back, unlike the mount
    /// point, which gets a number if another card has the same name. Two cards
    /// that share a name and a size cannot be told apart.
    pub fn last_from(&self, source: &Source) -> Option<LastIngest> {
        let total_bytes = source.total_bytes?;
        self.reports
            .iter()
            .filter_map(|(id, entry)| Some((id, entry.volume.as_ref()?)))
            .filter(|(_, ingest)| ingest.name == source.name && ingest.total_bytes == total_bytes)
            .max_by_key(|(id, ingest)| (&ingest.finished_at, *id))
            .map(|(id, ingest)| LastIngest {
                job_id: id.clone(),
                finished_at: ingest.finished_at.clone(),
                outcome: ingest.outcome,
            })
    }
}

fn index_path(store: &Store) -> PathBuf {
    store.root().join("last-ingests.json")
}

impl VolumeIngest {
    fn from_summary(summary: Summary) -> Option<Self> {
        let source = summary.source;
        Some(Self {
            name: source.is_volume.then_some(source.name)?,
            total_bytes: source.total_bytes?,
            finished_at: summary.finished_at,
            outcome: summary.outcome,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{File, FileTimes};
    use std::path::Path;

    use serde_json::{Value, json};
    use tempfile::TempDir;

    use super::*;

    const FIXTURE: &str = include_str!("../../../fixtures/report.json");

    fn store() -> (TempDir, Store) {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::at(folder.path());
        fs::create_dir(folder.path().join("reports")).unwrap();
        (folder, store)
    }

    /// Saves a report that ended at this minute of an hour.
    fn save(store: &Store, id: &str, minute: u32, change: impl Fn(&mut Value)) -> PathBuf {
        let mut report: Value = serde_json::from_str(FIXTURE).unwrap();
        report["job_id"] = json!(id);
        report["finished_at"] = json!(format!("2026-05-13T15:{minute}:00+01:00"));
        change(&mut report);
        let path = store.report_path(&id.parse().unwrap());
        fs::write(&path, report.to_string()).unwrap();
        path
    }

    fn card() -> Source {
        let report: Value = serde_json::from_str(FIXTURE).unwrap();
        serde_json::from_value(report["source"].clone()).unwrap()
    }

    fn last(store: &Store, source: &Source) -> Option<String> {
        let last = IngestIndex::load(store).last_from(source)?;
        Some(last.job_id.to_string())
    }

    fn modified(path: &Path) -> SystemTime {
        fs::metadata(path).unwrap().modified().unwrap()
    }

    #[test]
    fn the_newest_report_with_the_same_name_and_size_counts() {
        let (_folder, store) = store();
        assert_eq!(last(&store, &card()), None);
        save(&store, "20260513-141500-aaaa", 20, |_| {});
        save(&store, "20260513-141000-bbbb", 40, |_| {});
        save(&store, "20260513-141600-cccc", 50, |report| {
            report["source"]["name"] = json!("OTHER");
        });
        save(&store, "20260513-141700-dddd", 51, |report| {
            report["source"]["total_bytes"] = json!(1);
        });
        save(&store, "20260513-141800-eeee", 52, |report| {
            report["source"]["is_volume"] = json!(false);
        });
        fs::write(
            store.report_path(&"20260513-141900-ffff".parse().unwrap()),
            "{",
        )
        .unwrap();
        // The mount point changes when two cards share a name.
        let mut card = card();
        card.path = "/Volumes/EOS_DIGITAL 1".to_owned();
        assert_eq!(last(&store, &card).unwrap(), "20260513-141000-bbbb");
        card.total_bytes = None;
        assert_eq!(last(&store, &card), None);
    }

    #[test]
    fn only_new_and_changed_reports_are_read() {
        let (folder, store) = store();
        let old = save(&store, "20260513-141500-aaaa", 20, |_| {});
        assert_eq!(last(&store, &card()).unwrap(), "20260513-141500-aaaa");

        // Same time, other content: a report that is not read again.
        let time = modified(&old);
        fs::write(&old, "{").unwrap();
        let file = File::options().write(true).open(&old).unwrap();
        file.set_times(FileTimes::new().set_modified(time)).unwrap();
        let written = modified(&index_path(&store));
        assert_eq!(last(&store, &card()).unwrap(), "20260513-141500-aaaa");
        assert_eq!(modified(&index_path(&store)), written);

        let new = save(&store, "20260513-141600-bbbb", 30, |_| {});
        assert_eq!(last(&store, &card()).unwrap(), "20260513-141600-bbbb");
        fs::remove_file(new).unwrap();
        assert_eq!(last(&store, &card()).unwrap(), "20260513-141500-aaaa");

        fs::write(folder.path().join("last-ingests.json"), "garbage").unwrap();
        assert_eq!(last(&store, &card()), None, "the old report is read again");
    }
}
