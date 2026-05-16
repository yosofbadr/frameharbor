use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::disk::{Volume, identity};
use crate::error::{Error, Result, describe};
use crate::last_ingest::{IngestIndex, LastIngest};
use crate::store::Store;

/// A folder or volume that files are ingested from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub path: String,
    pub name: String,
    pub is_card: bool,
    pub is_volume: bool,
    pub camera: Option<String>,
    pub filesystem: Option<String>,
    pub total_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
    pub read_only: bool,
}

/// The document `frameharbor sources --json` prints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceList {
    pub sources: Vec<SourceEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceEntry {
    #[serde(flatten)]
    pub source: Source,
    /// The newest ingest from a volume with this name and size.
    #[serde(default)]
    pub last_ingest: Option<LastIngest>,
}

impl Source {
    /// Describes a source from its top folders. Does not walk the tree.
    pub fn inspect(path: &Path) -> Result<Self> {
        let path = absolute(path);
        let metadata = fs::metadata(&path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Error::SourceNotFound(path.clone()),
            _ => not_readable(&path, &error),
        })?;
        if !metadata.is_dir() {
            return Err(Error::SourceNotFound(path));
        }
        let structure = CardStructure::read(&path).map_err(|error| not_readable(&path, &error))?;
        let text = path.to_str().ok_or_else(|| Error::SourceNotReadable {
            path: path.clone(),
            reason: "the path is not valid UTF-8".to_owned(),
        })?;
        let volume = Volume::containing(&path).ok();
        let is_volume = volume
            .as_ref()
            .is_some_and(|volume| same_file(&volume.mount_point, &path));
        Ok(Self {
            path: text.to_owned(),
            name: folder_name(&path),
            is_card: structure.is_card,
            is_volume,
            camera: structure.brand.map(str::to_owned),
            filesystem: volume.as_ref().map(|volume| volume.filesystem.clone()),
            total_bytes: volume.as_ref().map(|volume| volume.total_bytes),
            free_bytes: volume.as_ref().map(|volume| volume.free_bytes),
            read_only: volume.is_some_and(|volume| volume.read_only),
        })
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        Path::new(&self.path)
    }
}

/// Every mounted volume that could be a source: cards first, then by name.
pub fn list_sources(store: &Store) -> Result<SourceList> {
    let volumes = Path::new("/Volumes");
    let entries = fs::read_dir(volumes).map_err(|error| not_readable(volumes, &error))?;
    let startup_disk = identity(Path::new("/")).ok();
    let mut sources: Vec<Source> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| identity(path).ok() != startup_disk)
        .filter_map(|path| Source::inspect(&path).ok())
        .filter(|source| source.is_volume)
        .collect();
    sources.sort_by_cached_key(|source| (!source.is_card, source.name.to_lowercase()));
    let history = IngestIndex::load(store);
    let sources = sources
        .into_iter()
        .map(|source| SourceEntry {
            last_ingest: history.last_from(&source),
            source,
        })
        .collect();
    Ok(SourceList { sources })
}

fn not_readable(path: &Path, error: &io::Error) -> Error {
    Error::SourceNotReadable {
        path: path.to_owned(),
        reason: describe(error),
    }
}

pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    matches!((identity(a), identity(b)), (Ok(a), Ok(b)) if a == b)
}

/// Makes a path absolute and tidy but keeps symlinks as the user wrote them,
/// so the path in a report is one they recognise.
pub(crate) fn absolute(path: &Path) -> PathBuf {
    let has_parent_steps = path
        .components()
        .any(|component| component == Component::ParentDir);
    if has_parent_steps && let Ok(resolved) = fs::canonicalize(path) {
        return resolved;
    }
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_owned())
        .components()
        .collect()
}

pub(crate) fn folder_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| "/".into(), |name| name.to_string_lossy())
        .into_owned()
}

/// What the top two levels of folders say about where a source came from.
struct CardStructure {
    is_card: bool,
    brand: Option<&'static str>,
}

impl CardStructure {
    const CARD_FOLDERS: [&str; 6] = ["DCIM", "AVCHD", "CLIPS001", "CONTENTS", "XDROOT", "BPAV"];
    const PRIVATE_FOLDERS: [&str; 3] = ["M4ROOT", "AVCHD", "XDROOT"];

    fn read(root: &Path) -> io::Result<Self> {
        let top = folders_in(root)?;
        let has = |name: &str| top.iter().any(|folder| folder == name);
        let inside = |name: &str| {
            if has(name) {
                folders_in(&root.join(name)).unwrap_or_default()
            } else {
                Vec::new()
            }
        };
        let private = inside("PRIVATE");
        let private_has = |name: &str| private.iter().any(|folder| folder == name);

        let is_card = Self::CARD_FOLDERS.into_iter().any(has)
            || Self::PRIVATE_FOLDERS.into_iter().any(private_has);
        let brand = inside("DCIM")
            .iter()
            .find_map(|folder| brand_of_dcim_folder(folder))
            .or_else(|| {
                let sony = private_has("M4ROOT") || private_has("XDROOT") || has("XDROOT");
                sony.then_some("Sony")
            })
            .or_else(|| {
                let canon = has("CLIPS001") || inside("CONTENTS").iter().any(|f| f == "CLIPS001");
                canon.then_some("Canon")
            });
        Ok(Self { is_card, brand })
    }
}

fn folders_in(path: &Path) -> io::Result<Vec<String>> {
    let mut folders: Vec<String> = fs::read_dir(path)?
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    folders.sort();
    Ok(folders)
}

/// DCF folder names are three digits and five characters the maker chooses,
/// such as `100CANON`. DJI and GoPro add their own on top.
fn brand_of_dcim_folder(folder: &str) -> Option<&'static str> {
    const MARKS: [(&str, &str); 19] = [
        ("CANON", "Canon"),
        ("EOS", "Canon"),
        ("MSDCF", "Sony"),
        ("NIKON", "Nikon"),
        ("NCD", "Nikon"),
        ("NZ", "Nikon"),
        ("FUJI", "Fujifilm"),
        ("PANA", "Panasonic"),
        ("OLYMP", "Olympus"),
        ("OMSYS", "OM System"),
        ("LEICA", "Leica"),
        ("GOPRO", "GoPro"),
        ("DJI", "DJI"),
        ("RICOH", "Ricoh"),
        ("PENTX", "Pentax"),
        ("SIGMA", "Sigma"),
        ("HASBL", "Hasselblad"),
        ("APPLE", "Apple"),
        ("INSTA", "Insta360"),
    ];
    let mark = folder
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '_')
        .to_ascii_uppercase();
    MARKS
        .into_iter()
        .find(|(prefix, _)| mark.starts_with(prefix))
        .map(|(_, brand)| brand)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inspect(folders: &[&str]) -> Source {
        let root = tempfile::tempdir().unwrap();
        for folder in folders {
            fs::create_dir_all(root.path().join(folder)).unwrap();
        }
        Source::inspect(root.path()).unwrap()
    }

    #[test]
    fn recognises_cards_and_brands_from_folders() {
        let cases: [(&[&str], bool, Option<&str>); 9] = [
            (&["DCIM/100CANON", "MISC"], true, Some("Canon")),
            (
                &["DCIM/100MSDCF", "PRIVATE/M4ROOT/CLIP"],
                true,
                Some("Sony"),
            ),
            (&["PRIVATE/M4ROOT/CLIP"], true, Some("Sony")),
            (&["DCIM/100_FUJI"], true, Some("Fujifilm")),
            (&["DCIM/DJI_001"], true, Some("DJI")),
            (&["DCIM/100MEDIA"], true, None),
            (&["CONTENTS/CLIPS001"], true, Some("Canon")),
            (&["PRIVATE/Documents"], false, None),
            (&["Holiday", "Contents"], false, None),
        ];
        for (folders, is_card, brand) in cases {
            let source = inspect(folders);
            assert_eq!(source.is_card, is_card, "{folders:?}");
            assert_eq!(source.camera.as_deref(), brand, "{folders:?}");
        }
    }

    #[test]
    fn a_missing_folder_and_a_file_are_not_sources() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("file");
        fs::write(&file, "").unwrap();
        for path in [root.path().join("missing"), file] {
            let error = Source::inspect(&path).unwrap_err();
            assert_eq!(error.code(), "source_not_found");
        }
    }

    #[test]
    fn paths_are_tidied_but_not_resolved() {
        assert_eq!(absolute(Path::new("/tmp/card/")), Path::new("/tmp/card"));
        assert_eq!(absolute(Path::new("/tmp/./card")), Path::new("/tmp/card"));
        assert!(absolute(Path::new("card")).is_absolute());
    }
}
