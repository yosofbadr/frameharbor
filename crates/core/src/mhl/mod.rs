//! ASC MHL: a record of what was copied, in a form other tools can check.
//!
//! A history is a folder called `ascmhl` next to the files it describes. Each
//! ingest adds one manifest with the files it copied. Files that were already
//! there and were not read are left out, which the standard asks for when files
//! are added to a folder.
//!
//! A new history goes into the deepest folder that the layout puts every file
//! of the job in: the card's folder for `{card}/{path}`, the destination itself
//! for `{date}`. If a history already exists at or above a file, inside the
//! destination, the file goes into the closest one instead, because a file
//! belongs to exactly one history.

mod format;
mod history;
mod xml;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::cancel::CancelToken;
use crate::error::describe;
use crate::time::LocalTime;

use format::Format;
use history::{HISTORY_FOLDER, History, KnownHashes};
use xml::{Action, HashedFile, Hashes, Manifest};

/// A file in a destination whose content this job has read and hashed.
pub(crate) struct HashedCopy {
    /// Relative to the destination.
    pub to: String,
    pub bytes: u64,
    pub xxh64: String,
}

/// What became of the histories of one destination.
#[derive(Default)]
pub(crate) struct Recorded {
    /// The manifests written, relative to the destination.
    pub manifests: Vec<String>,
    /// Why some files are in no manifest.
    pub error: Option<String>,
}

/// Adds the files of one job to the histories of one destination.
///
/// `job_folder` is where a new history goes, relative to the destination. The
/// caller makes sure that no other job writes histories at the same time.
pub(crate) fn record(
    destination: &Path,
    job_folder: &str,
    mut files: Vec<HashedCopy>,
    started_at: &LocalTime,
    cancel: &CancelToken,
) -> Recorded {
    let mut recorded = Recorded::default();
    files.retain(|file| {
        let possible = xml::can_hold(&file.to);
        if !possible {
            recorded.error = Some(format!("XML cannot hold the name {:?}.", file.to));
        }
        possible
    });
    // Resolved paths are spelled the way the file system lists them, which is
    // what other tools compare with.
    let root = match fs::canonicalize(destination) {
        Ok(root) => root,
        Err(error) => {
            recorded.error = Some(message(HISTORY_FOLDER, &describe(&error)));
            return recorded;
        }
    };
    for (scope, files) in by_history(&root, job_folder, files) {
        let label = relative(&scope.join(HISTORY_FOLDER), &root);
        match add_to_history(&scope, files, started_at, cancel) {
            Ok(Some(path)) => recorded.manifests.push(relative(&path, &root)),
            Ok(None) => {}
            Err(reason) => {
                recorded
                    .error
                    .get_or_insert_with(|| message(&label, &reason));
            }
        }
    }
    recorded
}

fn message(history: &str, reason: &str) -> String {
    format!("Cannot add to {history}: {reason}.")
}

/// Sorts files into the histories they belong to, with resolved paths.
fn by_history(
    root: &Path,
    job_folder: &str,
    files: Vec<HashedCopy>,
) -> BTreeMap<PathBuf, Vec<(PathBuf, HashedCopy)>> {
    let resolve = |path: &str| {
        let path = root.join(path);
        fs::canonicalize(&path)
            .ok()
            // A symlink can lead out of the destination.
            .filter(|resolved| resolved.starts_with(root))
            .unwrap_or(path)
    };
    let job_folder = resolve(job_folder);
    let mut histories: BTreeMap<PathBuf, Vec<_>> = BTreeMap::new();
    for file in files {
        let path = resolve(&file.to);
        let existing = path
            .ancestors()
            .skip(1)
            .take_while(|folder| folder.starts_with(root))
            .find(|folder| {
                folder.join(HISTORY_FOLDER).is_dir() && !folder.ends_with(HISTORY_FOLDER)
            });
        let scope = existing.unwrap_or(if path.starts_with(&job_folder) {
            &job_folder
        } else {
            root
        });
        histories
            .entry(scope.to_owned())
            .or_default()
            .push((path, file));
    }
    histories
}

/// Writes one manifest. `None` if there was nothing to put in it.
fn add_to_history(
    scope: &Path,
    files: Vec<(PathBuf, HashedCopy)>,
    started_at: &LocalTime,
    cancel: &CancelToken,
) -> Result<Option<PathBuf>, String> {
    let history = History::load(scope)?;
    let ignored = history.ignored()?;
    let mut entries = Vec::with_capacity(files.len());
    for (path, file) in files {
        let name = relative(&path, scope);
        if ignored
            .matched_path_or_any_parents(&name, false)
            .is_ignore()
        {
            continue;
        }
        let unreadable = |error| format!("cannot read {name}: {}", describe(&error));
        // FAT rounds the time of the source file, so ask the copy.
        let modified = fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .map_err(unreadable)?;
        let compared = match history.known(&name) {
            Some(known) => compare(&path, known, file.xxh64, cancel).map_err(unreadable)?,
            None => Some((Action::Original, vec![(Format::Xxh64, file.xxh64)])),
        };
        let Some((action, hashes)) = compared else {
            return Err("the job was cancelled".to_owned());
        };
        entries.push(HashedFile {
            path: name,
            bytes: file.bytes,
            modified: modified.into(),
            action,
            hashes,
        });
    }
    if entries.is_empty() {
        return Ok(None);
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let manifest = Manifest {
        created: LocalTime::now(),
        hostname: rustix::system::uname()
            .nodename()
            .to_string_lossy()
            .into_owned(),
        ignore: history.ignore_patterns(),
        files: entries,
    };
    history
        .append(&manifest, started_at)
        .map(Some)
        .map_err(|error| describe(&error))
}

/// Compares a file with what its history says about it. `None` if cancelled.
///
/// A history without an xxh64 hash for the file needs the file read once more,
/// in a format the history does have: only then may a new hash be `verified`.
fn compare(
    path: &Path,
    known: &KnownHashes,
    xxh64: String,
    cancel: &CancelToken,
) -> std::io::Result<Option<(Action, Hashes)>> {
    let action = |same: bool| {
        if same {
            Action::Verified
        } else {
            Action::Failed
        }
    };
    if let Some(expected) = known.get(&Format::Xxh64) {
        let action = action(expected.eq_ignore_ascii_case(&xxh64));
        return Ok(Some((action, vec![(Format::Xxh64, xxh64)])));
    }
    let Some((&format, expected)) = known.first_key_value() else {
        return Ok(Some((Action::Original, vec![(Format::Xxh64, xxh64)])));
    };
    let Some(found) = format.hash_file(path, cancel)? else {
        return Ok(None);
    };
    let action = action(match format {
        Format::C4 => *expected == found,
        _ => expected.eq_ignore_ascii_case(&found),
    });
    Ok(Some((
        action,
        vec![(format, found), (Format::Xxh64, xxh64)],
    )))
}

fn relative(path: &Path, folder: &Path) -> String {
    path.strip_prefix(folder)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use xxhash_rust::xxh64::xxh64;

    use super::format::c4;
    use super::*;

    /// A destination with files in it.
    struct Drive(TempDir);

    impl Drive {
        fn with(files: &[(&str, &str)]) -> Self {
            let drive = Self(tempfile::tempdir().unwrap());
            for (path, content) in files {
                drive.write(path, content);
            }
            drive
        }

        fn path(&self, relative: &str) -> PathBuf {
            self.0.path().join(relative)
        }

        fn write(&self, path: &str, content: &str) {
            let path = self.path(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }

        fn read(&self, path: &str) -> String {
            fs::read_to_string(self.path(path)).unwrap()
        }

        /// Writes a history of one manifest, the way another tool would.
        fn write_foreign_history(&self, folder: &str, body: &str) {
            let manifest = format!(
                "<hashlist version=\"2.0\" xmlns=\"urn:ASC:MHL:v2.0\"><creatorinfo>\
                 <creationdate>2026-01-02T03:04:05Z</creationdate><hostname>cart</hostname>\
                 <tool version=\"1\">Other</tool></creatorinfo>{body}</hashlist>"
            );
            let link = xml::Link {
                file: "0001_Reel_2026-01-02_030405Z.mhl".to_owned(),
                c4: c4(manifest.as_bytes()),
            };
            self.write(&format!("{folder}ascmhl/{}", link.file), &manifest);
            let chain = xml::chain(&[link]);
            self.write(&format!("{folder}ascmhl/ascmhl_chain.xml"), &chain);
        }

        fn record(&self, job_folder: &str, files: &[&str]) -> Recorded {
            let files = files.iter().map(|path| {
                let content = fs::read(self.path(path)).unwrap();
                HashedCopy {
                    to: (*path).to_owned(),
                    bytes: content.len() as u64,
                    xxh64: format!("{:016x}", xxh64(&content, 0)),
                }
            });
            let started_at = serde_json::from_str("\"2026-05-13T15:15:02+01:00\"").unwrap();
            record(
                self.0.path(),
                job_folder,
                files.collect(),
                &started_at,
                &CancelToken::new(),
            )
        }

        /// Records files and gives back the entries of the one new manifest.
        fn entries(&self, files: &[&str]) -> Vec<String> {
            let recorded = self.record("", files);
            assert_eq!(recorded.error, None);
            let [manifest] = &recorded.manifests[..] else {
                panic!("{:?}", recorded.manifests);
            };
            entries(&self.read(manifest))
        }
    }

    /// One line per file, such as `A.JPG md5:verified xxh64:verified`.
    fn entries(manifest: &str) -> Vec<String> {
        let document = roxmltree::Document::parse(manifest).unwrap();
        let files = document
            .descendants()
            .filter(|node| node.has_tag_name("hash"));
        files
            .map(|file| {
                let mut line = String::new();
                for node in file.children().filter(roxmltree::Node::is_element) {
                    match node.attribute("action") {
                        Some(action) => {
                            line.push_str(&format!(" {}:{action}", node.tag_name().name()));
                        }
                        None => line.push_str(node.text().unwrap()),
                    }
                }
                line
            })
            .collect()
    }

    #[test]
    fn each_job_adds_one_manifest_with_its_own_files() {
        let drive = Drive::with(&[("Lisbon/A.JPG", "a"), ("Lisbon/x/B.JPG", "b")]);
        let first = drive.record("Lisbon", &["Lisbon/x/B.JPG", "Lisbon/A.JPG"]);
        let first_name = "Lisbon/ascmhl/0001_Lisbon_2026-05-13_141502Z.mhl";
        assert_eq!(first.error, None);
        assert_eq!(first.manifests, [first_name]);
        let manifest = drive.read(first_name);
        let expected = ["A.JPG xxh64:original", "x/B.JPG xxh64:original"];
        assert_eq!(entries(&manifest), expected);

        drive.write("Lisbon/C.JPG", "c");
        let second = drive.record("Lisbon", &["Lisbon/C.JPG", "Lisbon/A.JPG"]);
        let second_name = "Lisbon/ascmhl/0002_Lisbon_2026-05-13_141502Z.mhl";
        assert_eq!(second.manifests, [second_name]);
        let expected = ["A.JPG xxh64:verified", "C.JPG xxh64:original"];
        assert_eq!(entries(&drive.read(second_name)), expected);

        assert_eq!(drive.read(first_name), manifest);
        let links = [first_name, second_name].map(|name| xml::Link {
            file: name.rsplit('/').next().unwrap().to_owned(),
            c4: c4(drive.read(name).as_bytes()),
        });
        let chain = drive.read("Lisbon/ascmhl/ascmhl_chain.xml");
        assert_eq!(chain, xml::chain(&links));
    }

    #[test]
    fn a_history_in_another_format_is_checked_in_that_format() {
        let drive = Drive::with(&[("A.JPG", "media-hash-list"), ("B.JPG", "new")]);
        drive.write_foreign_history(
            "",
            "<processinfo><process>in-place</process><ignore><pattern>*.tmp</pattern></ignore>\
             </processinfo><hashes>\
             <hash><path>A.JPG</path>\
             <md5 action=\"original\">9DB0FC9F30F5EE70041A7538809E2858</md5></hash>\
             <hash><path>B.JPG</path>\
             <md5 action=\"original\">9db0fc9f30f5ee70041a7538809e2858</md5></hash></hashes>",
        );
        let expected = [
            "A.JPG md5:verified xxh64:verified",
            "B.JPG md5:failed xxh64:failed",
        ];
        assert_eq!(drive.entries(&["A.JPG", "B.JPG"]), expected);

        // A failed hash is no reference for later. The new format is, where
        // the file was right.
        drive.write("C.tmp", "ignored by the other tool");
        let expected = [
            "A.JPG xxh64:verified",
            "B.JPG md5:failed xxh64:failed",
            "D.JPG xxh64:original",
        ];
        drive.write("D.JPG", "d");
        let files = ["A.JPG", "B.JPG", "C.tmp", "D.JPG"];
        let recorded = drive.record("", &files);
        let manifest = drive.read(&recorded.manifests[0]);
        assert_eq!(entries(&manifest), expected);
        assert!(manifest.contains("<pattern>*.tmp</pattern>"));
        assert!(recorded.manifests[0].starts_with("ascmhl/0003_"));
    }

    #[test]
    fn a_renamed_file_keeps_its_hash_and_frees_its_old_name() {
        let drive = Drive::with(&[("NEW.JPG", "media-hash-list"), ("OLD.JPG", "other")]);
        drive.write_foreign_history(
            "",
            "<hashes><hash><path>NEW.JPG</path>\
             <xxh64 action=\"verified\">584b2ea1974f2b7c</xxh64>\
             <previousPath>OLD.JPG</previousPath></hash></hashes>",
        );
        let expected = ["NEW.JPG xxh64:verified", "OLD.JPG xxh64:original"];
        assert_eq!(drive.entries(&["NEW.JPG", "OLD.JPG"]), expected);
    }

    #[test]
    fn a_file_goes_into_the_closest_history_above_it() {
        let files = ["Reel/x/A.JPG", "Lisbon/B.JPG"];
        let drive = Drive::with(&files.map(|path| (path, "content")));
        drive.write_foreign_history("Reel/", "<hashes/>");
        let recorded = drive.record("", &files);
        assert_eq!(recorded.error, None);
        assert_eq!(recorded.manifests.len(), 2);
        let expected = ["Lisbon/B.JPG xxh64:original"];
        assert_eq!(entries(&drive.read(&recorded.manifests[0])), expected);
        assert!(recorded.manifests[1].starts_with("Reel/ascmhl/0002_Reel_"));
        let expected = ["x/A.JPG xxh64:original"];
        assert_eq!(entries(&drive.read(&recorded.manifests[1])), expected);
    }

    #[test]
    fn a_history_that_does_not_match_its_chain_is_left_alone() {
        let count = |drive: &Drive| fs::read_dir(drive.path("ascmhl")).unwrap().count();
        let manifest = "ascmhl/0001_Reel_2026-01-02_030405Z.mhl";
        let refusal = |change: &dyn Fn(&Drive)| {
            let drive = Drive::with(&[("A.JPG", "a")]);
            drive.write_foreign_history("", "<hashes/>");
            change(&drive);
            let before = count(&drive);
            let recorded = drive.record("", &["A.JPG"]);
            assert_eq!(recorded.manifests, [""; 0]);
            assert_eq!(count(&drive), before);
            recorded.error.unwrap()
        };
        let changed = refusal(&|drive| {
            let text = drive.read(manifest);
            drive.write(manifest, &format!("{text}\n"));
        });
        assert_eq!(
            changed,
            "Cannot add to ascmhl: 0001_Reel_2026-01-02_030405Z.mhl was changed after it was \
             written."
        );
        let lost = refusal(&|drive| fs::remove_file(drive.path(manifest)).unwrap());
        assert!(lost.contains("No such file"), "{lost}");
        let unchained =
            refusal(&|drive| fs::remove_file(drive.path("ascmhl/ascmhl_chain.xml")).unwrap());
        assert_eq!(
            unchained,
            "Cannot add to ascmhl: ascmhl_chain.xml is missing."
        );
        let garbled = refusal(&|drive| drive.write("ascmhl/ascmhl_chain.xml", "<x/>"));
        assert!(garbled.contains("not an ASC MHL 2.0 file"), "{garbled}");
    }

    #[test]
    fn a_manifest_that_a_crash_left_out_of_the_chain_is_put_back() {
        let drive = Drive::with(&[("A.JPG", "a"), ("B.JPG", "b")]);
        let first = drive.record("", &["A.JPG"]);
        fs::remove_file(drive.path("ascmhl/ascmhl_chain.xml")).unwrap();
        // What macOS leaves next to files on FAT volumes.
        drive.write(
            &first.manifests[0].replace("ascmhl/", "ascmhl/._"),
            "\u{0}\u{5}",
        );

        let expected = ["A.JPG xxh64:verified", "B.JPG xxh64:original"];
        assert_eq!(drive.entries(&["A.JPG", "B.JPG"]), expected);
        let chain = drive.read("ascmhl/ascmhl_chain.xml");
        assert_eq!(chain.matches("<hashlist ").count(), 2);
    }

    #[test]
    fn names_that_a_manifest_cannot_or_must_not_hold_are_left_out() {
        let bell = "bell\u{7}.JPG";
        let drive = Drive::with(&[("A.JPG", "a"), (bell, "b"), (".frameharbor/x.json", "{}")]);
        let recorded = drive.record("", &["A.JPG", bell, ".frameharbor/x.json"]);
        let error = recorded.error.unwrap();
        assert_eq!(error, r#"XML cannot hold the name "bell\u{7}.JPG"."#);
        let manifest = drive.read(&recorded.manifests[0]);
        assert_eq!(entries(&manifest), ["A.JPG xxh64:original"]);

        let nothing = drive.record("", &[".frameharbor/x.json"]);
        assert_eq!((nothing.manifests.len(), nothing.error), (0, None));
    }
}
