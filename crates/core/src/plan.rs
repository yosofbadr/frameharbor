use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rustix::fs::Access;
use serde::{Deserialize, Serialize};

use crate::cancel::CancelToken;
use crate::disk::{Volume, identity};
use crate::error::{Error, Result};
use crate::hash::{Buffer, Digests, hash_file};
use crate::layout::{JobLabels, Layout};
use crate::media::{Kind, split_name};
use crate::scan::{MediaFile, Tally, join, scan, split_path};
use crate::size::human_size;
use crate::source::{Source, absolute, folder_name, same_file};
use crate::time::whole_seconds;

const REHASH_BUFFER_BYTES: usize = 4 << 20;

/// What to copy, where to, and how to arrange it there.
#[derive(Debug, Clone, Default)]
pub struct PlanOptions {
    pub destinations: Vec<PathBuf>,
    pub layout: Layout,
    /// The shoot name that `{name}` renders as.
    pub name: Option<String>,
    /// Replaces the detected camera.
    pub camera: Option<String>,
    /// Kinds to copy. `None` copies everything.
    pub only: Option<Vec<Kind>>,
    /// Decide whether a file already exists by content, not size and time.
    pub rehash_existing: bool,
}

/// The decisions for one ingest: for every file and destination, the path it
/// goes to and whether it is already there.
#[derive(Debug, Clone)]
pub struct Plan {
    pub source: Source,
    pub layout: Layout,
    pub name: Option<String>,
    /// The deepest folder that every file goes into, relative to a destination.
    /// Empty if that is the destination itself.
    pub job_folder: String,
    pub files: Vec<PlannedFile>,
    pub destinations: Vec<PlannedDestination>,
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub file: MediaFile,
    /// The hashes of the source file, known in advance only when existing files
    /// are rehashed.
    pub digests: Option<Digests>,
    /// One per destination, in the same order.
    pub copies: Vec<PlannedCopy>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedCopy {
    /// Relative to the destination.
    pub to: String,
    pub existing: bool,
}

/// The document `frameharbor plan --json` prints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanSummary {
    pub source: Source,
    pub layout: String,
    pub name: Option<String>,
    pub files: u64,
    pub bytes: u64,
    pub destinations: Vec<PlannedDestination>,
    pub folders: Vec<FolderSummary>,
    pub problems: Vec<Problem>,
    pub ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<PlanEntry>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedDestination {
    pub path: String,
    pub free_bytes: Option<u64>,
    pub copy: Tally,
    pub existing: Tally,
    pub enough_space: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSummary {
    pub path: String,
    #[serde(flatten)]
    pub tally: Tally,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanEntry {
    pub path: String,
    pub to: String,
    pub bytes: u64,
    pub kind: Kind,
}

/// A reason the plan cannot be carried out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub code: ProblemCode,
    pub message: String,
    pub destination: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemCode {
    SourceEmpty,
    NoDestination,
    DestinationMissing,
    DestinationNotWritable,
    NotEnoughSpace,
    DestinationInsideSource,
    SourceInsideDestination,
    DuplicateDestination,
}

/// Scans the source and decides where everything goes. Writes nothing.
pub fn plan(source: &Path, options: &PlanOptions, cancel: &CancelToken) -> Result<Plan> {
    let mut inventory = scan(source, cancel)?;
    if let Some(camera) = non_blank(options.camera.as_deref()) {
        inventory.source.camera = Some(camera);
    }
    let source = inventory.source;
    let name = non_blank(options.name.as_deref());
    let files: Vec<MediaFile> = inventory
        .files
        .into_iter()
        .filter(|file| {
            let wanted = options.only.as_ref();
            wanted.is_none_or(|kinds| kinds.contains(&file.kind))
        })
        .collect();

    let labels = JobLabels {
        card: &source.name,
        camera: source.camera.as_deref(),
        name: name.as_deref(),
    };
    let job_folder = files.first().map_or(String::new(), |file| {
        options.layout.job_folder(file, labels)
    });
    let targets: Vec<Target> = options
        .destinations
        .iter()
        .map(|path| Target::resolve(path, source.root()))
        .collect();
    let mut resolver = Resolver {
        source: source.root(),
        targets: &targets,
        // Without a destination, names are still worked out for the preview.
        claimed: vec![HashSet::new(); targets.len().max(1)],
        rehash: options
            .rehash_existing
            .then(|| Buffer::new(REHASH_BUFFER_BYTES)),
        cancel,
    };
    let files = files
        .into_iter()
        .map(|file| {
            let folder = options.layout.folder(&file, labels);
            resolver.resolve(file, &folder)
        })
        .collect::<Result<Vec<_>>>()?;

    let (destinations, mut problems) = assess(&targets, &files);
    if files.is_empty() {
        let message = if options.only.is_some() {
            format!("{} has no files of the selected kinds.", source.name)
        } else {
            format!("{} has no files to copy.", source.name)
        };
        problems.insert(0, Problem::new(ProblemCode::SourceEmpty, message, None));
    }
    Ok(Plan {
        source,
        layout: options.layout.clone(),
        name,
        job_folder,
        files,
        destinations,
        problems,
    })
}

fn non_blank(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

impl Problem {
    fn new(code: ProblemCode, message: String, destination: Option<&Target>) -> Self {
        Self {
            code,
            message,
            destination: destination.map(Target::path_text),
        }
    }
}

/// A destination folder and what the file system says about it.
struct Target {
    path: PathBuf,
    volume: Option<Volume>,
    device: Option<u64>,
    problem: Option<(ProblemCode, String)>,
}

impl Target {
    fn resolve(path: &Path, source: &Path) -> Self {
        let path = absolute(path);
        // The folder may not exist yet. Then its parent answers for it.
        let anchor = if path.exists() {
            Some(path.as_path())
        } else {
            path.parent().filter(|parent| {
                // A missing folder in /Volumes is a drive that is not plugged in.
                parent.is_dir() && *parent != Path::new("/Volumes")
            })
        };
        let volume = anchor.and_then(|anchor| Volume::containing(anchor).ok());
        let mut target = Self {
            device: anchor
                .and_then(|anchor| identity(anchor).ok())
                .map(|id| id.0),
            volume,
            problem: None,
            path: path.clone(),
        };
        target.problem = target.find_problem(anchor, source);
        target
    }

    fn find_problem(&self, anchor: Option<&Path>, source: &Path) -> Option<(ProblemCode, String)> {
        let name = folder_name(&self.path);
        let Some(anchor) = anchor else {
            let message = format!("{} is not available.", self.path.display());
            return Some((ProblemCode::DestinationMissing, message));
        };
        if !anchor.is_dir() {
            let message = format!("{} is not a folder.", self.path.display());
            return Some((ProblemCode::DestinationMissing, message));
        }
        if is_inside(anchor, source) {
            let message = format!("{name} is inside the source.");
            return Some((ProblemCode::DestinationInsideSource, message));
        }
        if anchor == self.path && is_inside(source, anchor) {
            let message = format!("The source is inside {name}.");
            return Some((ProblemCode::SourceInsideDestination, message));
        }
        let read_only = self.volume.as_ref().is_some_and(|volume| volume.read_only);
        if read_only || rustix::fs::access(anchor, Access::WRITE_OK | Access::EXEC_OK).is_err() {
            let message = format!("{} is not writable.", self.label());
            return Some((ProblemCode::DestinationNotWritable, message));
        }
        None
    }

    fn label(&self) -> String {
        self.volume
            .as_ref()
            .and_then(Volume::name)
            .map_or_else(|| folder_name(&self.path), str::to_owned)
    }

    fn path_text(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }

    fn same_folder(&self, other: &Self) -> bool {
        same_file(&self.path, &other.path)
            || self.path_text().to_lowercase() == other.path_text().to_lowercase()
    }
}

fn is_inside(path: &Path, folder: &Path) -> bool {
    let (Ok(path), Ok(folder)) = (fs::canonicalize(path), identity(folder)) else {
        return false;
    };
    path.ancestors()
        .any(|ancestor| identity(ancestor).is_ok_and(|id| id == folder))
}

/// Picks a free or already identical path for each file in each destination.
struct Resolver<'a> {
    source: &'a Path,
    targets: &'a [Target],
    /// Paths taken by earlier files of this plan, one set per destination.
    /// Lower case, because most camera and Mac volumes ignore case.
    claimed: Vec<HashSet<String>>,
    /// Present when existing files are compared by content.
    rehash: Option<Buffer>,
    cancel: &'a CancelToken,
}

impl Resolver<'_> {
    fn resolve(&mut self, file: MediaFile, folder: &str) -> Result<PlannedFile> {
        let mut digests = None;
        let mut copies = Vec::with_capacity(self.claimed.len());
        for index in 0..self.claimed.len() {
            copies.push(self.place(&file, folder, index, &mut digests)?);
        }
        Ok(PlannedFile {
            file,
            digests,
            copies,
        })
    }

    fn place(
        &mut self,
        file: &MediaFile,
        folder: &str,
        index: usize,
        digests: &mut Option<Digests>,
    ) -> Result<PlannedCopy> {
        for to in candidates(folder, file.name()) {
            if self.claimed[index].contains(&to.to_lowercase()) {
                continue;
            }
            let existing = match self.targets.get(index) {
                Some(target) => self.compare(file, target, &to, digests)?,
                None => Occupant::Nothing,
            };
            if existing != Occupant::Different {
                self.claimed[index].insert(to.to_lowercase());
                return Ok(PlannedCopy {
                    to,
                    existing: existing == Occupant::Identical,
                });
            }
        }
        unreachable!("candidates never end")
    }

    fn compare(
        &mut self,
        file: &MediaFile,
        target: &Target,
        to: &str,
        digests: &mut Option<Digests>,
    ) -> Result<Occupant> {
        let path = target.path.join(to);
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            return Ok(Occupant::Nothing);
        };
        if !metadata.is_file() || metadata.len() != file.bytes {
            return Ok(Occupant::Different);
        }
        let identical = if self.rehash.is_some() {
            if digests.is_none() {
                *digests = self.hash(&self.source.join(&file.path))?;
            }
            digests.is_some() && self.hash(&path)? == *digests
        } else {
            let step = target
                .volume
                .as_ref()
                .map_or(1, Volume::seconds_per_timestamp);
            let time = |time| whole_seconds(time).div_euclid(step);
            metadata
                .modified()
                .is_ok_and(|modified| time(modified) == time(file.modified))
        };
        Ok(if identical {
            Occupant::Identical
        } else {
            Occupant::Different
        })
    }

    /// `None` if the file cannot be read. The copy will then report why.
    fn hash(&mut self, path: &Path) -> Result<Option<Digests>> {
        let Some(buffer) = &mut self.rehash else {
            return Ok(None);
        };
        match hash_file(path, buffer, |_| !self.cancel.is_cancelled()) {
            Ok(None) => Err(Error::Cancelled),
            Ok(digests) => Ok(digests),
            Err(_) => Ok(None),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Occupant {
    Nothing,
    Identical,
    Different,
}

/// `IMG.JPG`, `IMG-2.JPG`, `IMG-3.JPG` and so on, inside `folder`.
pub(crate) fn candidates(folder: &str, name: &str) -> impl Iterator<Item = String> {
    let (stem, extension) = split_name(name);
    let extension = extension.map_or(String::new(), |extension| format!(".{extension}"));
    std::iter::once(join(folder, name))
        .chain((2_u64..).map(move |number| join(folder, &format!("{stem}-{number}{extension}"))))
}

/// Sums up each destination and lists what is wrong with it.
fn assess(targets: &[Target], files: &[PlannedFile]) -> (Vec<PlannedDestination>, Vec<Problem>) {
    if targets.is_empty() {
        let message = "Choose at least one destination.".to_owned();
        let problem = Problem::new(ProblemCode::NoDestination, message, None);
        return (Vec::new(), vec![problem]);
    }

    let mut problems = Vec::new();
    let mut tallies = vec![(Tally::default(), Tally::default()); targets.len()];
    // Destinations on one volume compete for the same space.
    let mut needed: BTreeMap<Option<u64>, u64> = BTreeMap::new();
    for (index, target) in targets.iter().enumerate() {
        let block = target
            .volume
            .as_ref()
            .map_or(1, |volume| volume.block_bytes);
        let (copy, existing) = &mut tallies[index];
        for file in files {
            let bytes = file.file.bytes;
            if file.copies[index].existing {
                existing.add(bytes);
            } else {
                copy.add(bytes);
                *needed.entry(target.device).or_default() += bytes.next_multiple_of(block);
            }
        }
    }

    let mut destinations = Vec::with_capacity(targets.len());
    for (index, (target, (copy, existing))) in targets.iter().zip(tallies).enumerate() {
        let free_bytes = target.volume.as_ref().map(|volume| volume.free_bytes);
        let needed_bytes = needed.get(&target.device).copied().unwrap_or(0);
        let enough_space = free_bytes.is_none_or(|free| needed_bytes <= free);

        if let Some((code, message)) = &target.problem {
            problems.push(Problem::new(*code, message.clone(), Some(target)));
        } else if targets[..index].iter().any(|t| t.same_folder(target)) {
            let message = format!("{} is listed twice.", folder_name(&target.path));
            problems.push(Problem::new(
                ProblemCode::DuplicateDestination,
                message,
                Some(target),
            ));
        } else if !enough_space {
            let message = format!(
                "{} needs {} but has {} free.",
                target.label(),
                human_size(needed_bytes),
                human_size(free_bytes.unwrap_or(0)),
            );
            problems.push(Problem::new(
                ProblemCode::NotEnoughSpace,
                message,
                Some(target),
            ));
        }
        destinations.push(PlannedDestination {
            path: target.path_text(),
            free_bytes,
            copy,
            existing,
            enough_space,
        });
    }
    (destinations, problems)
}

impl Plan {
    #[must_use]
    pub fn total(&self) -> Tally {
        let mut total = Tally::default();
        for file in &self.files {
            total.add(file.file.bytes);
        }
        total
    }

    /// Turns the plan's problems, if any, into the error an ingest reports.
    pub fn ensure_ready(&self) -> Result<()> {
        if self.problems.is_empty() {
            Ok(())
        } else if self.destinations.is_empty() {
            Err(Error::NoDestination)
        } else {
            Err(Error::NotReady(self.problems.clone()))
        }
    }

    /// Paths in the summary are those of the first destination. The others
    /// differ only where a name is already taken there.
    #[must_use]
    pub fn summary(&self, with_entries: bool) -> PlanSummary {
        let total = self.total();
        let mut folders: BTreeMap<&str, Tally> = BTreeMap::new();
        for file in &self.files {
            folders
                .entry(split_path(&file.copies[0].to).0)
                .or_default()
                .add(file.file.bytes);
        }
        PlanSummary {
            source: self.source.clone(),
            layout: self.layout.to_string(),
            name: self.name.clone(),
            files: total.files,
            bytes: total.bytes,
            destinations: self.destinations.clone(),
            folders: folders
                .into_iter()
                .map(|(path, tally)| FolderSummary {
                    path: path.to_owned(),
                    tally,
                })
                .collect(),
            problems: self.problems.clone(),
            ready: self.problems.is_empty(),
            entries: with_entries.then(|| {
                self.files
                    .iter()
                    .map(|planned| PlanEntry {
                        path: planned.file.path.clone(),
                        to: planned.copies[0].to.clone(),
                        bytes: planned.file.bytes,
                        kind: planned.file.kind,
                    })
                    .collect()
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::candidates;

    fn first_three(folder: &str, name: &str) -> Vec<String> {
        candidates(folder, name).take(3).collect()
    }

    #[test]
    fn a_number_goes_between_stem_and_extension() {
        let expected = ["a/IMG.CR3", "a/IMG-2.CR3", "a/IMG-3.CR3"];
        assert_eq!(first_three("a", "IMG.CR3"), expected);
        let expected = ["take.1.wav", "take.1-2.wav", "take.1-3.wav"];
        assert_eq!(first_three("", "take.1.wav"), expected);
    }

    #[test]
    fn a_number_goes_last_without_an_extension() {
        assert_eq!(first_three("", "LOG"), ["LOG", "LOG-2", "LOG-3"]);
        let expected = [".hidden", ".hidden-2", ".hidden-3"];
        assert_eq!(first_three("", ".hidden"), expected);
    }
}
