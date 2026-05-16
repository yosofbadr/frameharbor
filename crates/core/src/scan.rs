use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, FileType, Metadata};
use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::camera;
use crate::cancel::CancelToken;
use crate::error::{Error, Result, describe};
use crate::job::JobId;
use crate::media::{self, Kind};
use crate::source::Source;
use crate::time::LocalTime;

/// A number of files and their combined size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    pub files: u64,
    pub bytes: u64,
}

impl Tally {
    pub(crate) fn add(&mut self, bytes: u64) {
        self.files += 1;
        self.bytes += bytes;
    }
}

/// Everything found on a source, sorted by path.
#[derive(Debug, Clone)]
pub struct Inventory {
    pub source: Source,
    pub files: Vec<MediaFile>,
    pub ignored: u64,
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Clone)]
pub struct MediaFile {
    /// Relative to the source, with `/` separators.
    pub path: String,
    pub bytes: u64,
    pub kind: Kind,
    /// The kind that `{kind}` is rendered from: a sidecar takes its parent's.
    pub layout_kind: Kind,
    pub captured: LocalTime,
    pub modified: SystemTime,
}

impl MediaFile {
    #[must_use]
    pub fn name(&self) -> &str {
        split_path(&self.path).1
    }
}

/// An entry that was seen but cannot be copied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub path: String,
    pub reason: String,
}

/// The document `frameharbor scan --json` prints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanSummary {
    pub source: Source,
    pub files: u64,
    pub bytes: u64,
    pub kinds: Vec<KindSummary>,
    pub captured: Option<CaptureRange>,
    pub days: Vec<DaySummary>,
    pub ignored: u64,
    pub skipped: Vec<Skipped>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<ScanEntry>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindSummary {
    pub kind: Kind,
    #[serde(flatten)]
    pub tally: Tally,
    pub extensions: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureRange {
    pub from: LocalTime,
    pub to: LocalTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaySummary {
    pub date: String,
    #[serde(flatten)]
    pub tally: Tally,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanEntry {
    pub path: String,
    pub bytes: u64,
    pub kind: Kind,
    pub captured: LocalTime,
}

/// Walks a source and classifies every file on it.
pub fn scan(source: &Path, cancel: &CancelToken) -> Result<Inventory> {
    let source = Source::inspect(source)?;
    let Walk {
        mut files,
        ignored,
        mut skipped,
        ..
    } = Walk::of(source.root(), cancel)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    skipped.sort_by(|a, b| a.path.cmp(&b.path));
    follow_parents(&mut files);

    let mut inventory = Inventory {
        source,
        files,
        ignored,
        skipped,
    };
    if let Some(camera) = inventory.detect_camera() {
        inventory.source.camera = Some(camera);
    }
    Ok(inventory)
}

/// The files on a source, without reading any of them.
pub(crate) fn list(root: &Path) -> Result<Vec<MediaFile>> {
    Ok(Walk::of(root, &CancelToken::new())?.files)
}

struct Walk<'a> {
    cancel: &'a CancelToken,
    files: Vec<MediaFile>,
    ignored: u64,
    skipped: Vec<Skipped>,
}

impl<'a> Walk<'a> {
    fn of(root: &Path, cancel: &'a CancelToken) -> Result<Self> {
        let mut walk = Self {
            cancel,
            files: Vec::new(),
            ignored: 0,
            skipped: Vec::new(),
        };
        walk.folder(root, "")?;
        Ok(walk)
    }

    fn folder(&mut self, folder: &Path, relative: &str) -> Result<()> {
        if self.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if relative.is_empty() => {
                return Err(Error::SourceNotReadable {
                    path: folder.to_owned(),
                    reason: describe(&error),
                });
            }
            Err(error) => {
                self.skip(relative, describe(&error));
                return Ok(());
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    self.skip(relative, describe(&error));
                    continue;
                }
            };
            let name = entry.file_name();
            let path = join(relative, &name.to_string_lossy());
            let Some(name) = name.to_str() else {
                self.skip(&path, "name is not valid UTF-8");
                continue;
            };
            if media::is_system_entry(name) || JobId::of_partial(name).is_some() {
                self.ignored += 1;
                continue;
            }
            match entry.metadata() {
                Ok(metadata) if metadata.is_dir() => self.folder(&entry.path(), &path)?,
                Ok(metadata) if metadata.is_file() => self.file(path, name, &metadata),
                Ok(metadata) => self.skip(&path, special_file(metadata.file_type())),
                Err(error) => self.skip(&path, describe(&error)),
            }
        }
        Ok(())
    }

    fn file(&mut self, path: String, name: &str, metadata: &Metadata) {
        let kind = Kind::of_file(name);
        let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        self.files.push(MediaFile {
            path,
            bytes: metadata.len(),
            kind,
            layout_kind: kind,
            captured: modified.into(),
            modified,
        });
    }

    fn skip(&mut self, path: &str, reason: impl Into<String>) {
        self.skipped.push(Skipped {
            path: path.to_owned(),
            reason: reason.into(),
        });
    }
}

fn special_file(kind: FileType) -> &'static str {
    if kind.is_symlink() {
        "symlink"
    } else if kind.is_socket() {
        "socket"
    } else if kind.is_fifo() {
        "pipe"
    } else {
        "device"
    }
}

/// Gives sidecars and unknown files the date and kind of the photo or video
/// they belong to, so a layout never separates them.
///
/// Both naming habits count: `IMG_0001.XMP` and `IMG_0001.CR3.dop`.
fn follow_parents(files: &mut [MediaFile]) {
    let mut parents: HashMap<String, usize> = HashMap::new();
    for (index, file) in files.iter().enumerate() {
        if !matches!(file.kind, Kind::Raw | Kind::Photo | Kind::Video) {
            continue;
        }
        let path = file.path.to_lowercase();
        let stem = path_stem(&path).to_owned();
        parents.insert(path, index);
        parents
            .entry(stem)
            .and_modify(|best| {
                if file.kind < files[*best].kind {
                    *best = index;
                }
            })
            .or_insert(index);
    }
    for index in 0..files.len() {
        if !matches!(files[index].kind, Kind::Sidecar | Kind::Other) {
            continue;
        }
        let path = files[index].path.to_lowercase();
        if let Some(&parent) = parents.get(path_stem(&path)) {
            files[index].captured = files[parent].captured.clone();
            files[index].layout_kind = files[parent].kind;
        }
    }
}

impl Inventory {
    fn detect_camera(&self) -> Option<String> {
        [Kind::Photo, Kind::Raw].into_iter().find_map(|kind| {
            let images = self.files.iter().filter(|file| file.kind == kind);
            camera::detect(self.source.root(), images.map(|file| file.path.as_str()))
        })
    }

    #[must_use]
    pub fn summary(&self, with_entries: bool) -> ScanSummary {
        let mut total = Tally::default();
        let mut kinds: BTreeMap<Kind, (Tally, BTreeSet<String>)> = BTreeMap::new();
        let mut days: BTreeMap<String, Tally> = BTreeMap::new();
        for file in &self.files {
            total.add(file.bytes);
            let (tally, extensions) = kinds.entry(file.kind).or_default();
            tally.add(file.bytes);
            extensions.extend(media::extension(file.name()).map(str::to_uppercase));
            days.entry(file.captured.date())
                .or_default()
                .add(file.bytes);
        }
        let times = || self.files.iter().map(|file| &file.captured);
        let captured = times()
            .min()
            .zip(times().max())
            .map(|(from, to)| CaptureRange {
                from: from.clone(),
                to: to.clone(),
            });
        ScanSummary {
            source: self.source.clone(),
            files: total.files,
            bytes: total.bytes,
            kinds: kinds
                .into_iter()
                .map(|(kind, (tally, extensions))| KindSummary {
                    kind,
                    tally,
                    extensions,
                })
                .collect(),
            captured,
            days: days
                .into_iter()
                .map(|(date, tally)| DaySummary { date, tally })
                .collect(),
            ignored: self.ignored,
            skipped: self.skipped.clone(),
            entries: with_entries.then(|| {
                self.files
                    .iter()
                    .map(|file| ScanEntry {
                        path: file.path.clone(),
                        bytes: file.bytes,
                        kind: file.kind,
                        captured: file.captured.clone(),
                    })
                    .collect()
            }),
        }
    }
}

pub(crate) fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// Splits a relative path into its folder (possibly empty) and file name.
pub(crate) fn split_path(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn path_stem(path: &str) -> &str {
    let name = split_path(path).1;
    let extension = media::extension(name).map_or(0, |extension| extension.len() + 1);
    &path[..path.len() - extension]
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn file(path: &str, day: u64) -> MediaFile {
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs((20_000 + day) * 86_400);
        let kind = Kind::of_file(path);
        MediaFile {
            path: path.to_owned(),
            bytes: 1,
            kind,
            layout_kind: kind,
            captured: modified.into(),
            modified,
        }
    }

    #[test]
    fn sidecars_take_date_and_kind_from_their_parent() {
        let mut files = [
            file("DCIM/A.CR3", 1),
            file("DCIM/A.CR3.dop", 9),
            file("DCIM/A.JPG", 2),
            file("DCIM/a.xmp", 9),
            file("DCIM/B.MP4", 3),
            file("DCIM/B.THM", 9),
            file("DCIM/B.bin", 9),
            file("DCIM/B.WAV", 9),
            file("MISC/A.XMP", 9),
        ];
        follow_parents(&mut files);
        let followed: Vec<_> = files
            .iter()
            .map(|file| (file.captured.clone(), file.layout_kind))
            .collect();
        let expect = |day, kind| (file("x", day).captured, kind);
        assert_eq!(followed[1], expect(1, Kind::Raw));
        assert_eq!(followed[3], expect(1, Kind::Raw), "raw wins over photo");
        assert_eq!(followed[5], expect(3, Kind::Video));
        assert_eq!(followed[6], expect(3, Kind::Video));
        assert_eq!(followed[7], expect(9, Kind::Audio), "audio keeps its own");
        assert_eq!(followed[8], expect(9, Kind::Sidecar), "other folder");
    }

    #[test]
    fn path_helpers_handle_dots_in_folders() {
        assert_eq!(path_stem("a.b/c"), "a.b/c");
        assert_eq!(path_stem("a.b/c.d"), "a.b/c");
        assert_eq!(split_path("c.d"), ("", "c.d"));
        assert_eq!(join("", "c"), "c");
    }
}
