use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use roxmltree::{Document, Node};

use super::format::{Format, c4};
use super::xml::{self, CHAIN_NAMESPACE, Link, MANIFEST_NAMESPACE, Manifest, TOOL};
use crate::disk::{replace_file_durably, sync_directory};
use crate::error::describe;
use crate::media::SYSTEM_ENTRIES;
use crate::source::folder_name;
use crate::time::LocalTime;

pub(super) const HISTORY_FOLDER: &str = "ascmhl";
const CHAIN_FILE: &str = "ascmhl_chain.xml";

/// Leaves room for the number, the time and the extension in a file name.
const MAX_NAME_BYTES: usize = 200;

/// The first hash in each format that a history has for one file.
pub(super) type KnownHashes = BTreeMap<Format, String>;

/// An `ascmhl` folder: every manifest written so far and the chain file that
/// lists them.
pub(super) struct History {
    /// The folder the history is about, which holds the `ascmhl` folder.
    scope: PathBuf,
    chain: Vec<Link>,
    known: HashMap<String, KnownHashes>,
    ignore: Vec<String>,
}

impl History {
    /// Reads the history of a folder. A folder without one gives an empty one.
    ///
    /// Refuses a history that does not match its chain file. Adding to it
    /// would put a new seal on something that was changed or lost.
    pub fn load(scope: &Path) -> Result<Self, String> {
        let mut history = Self {
            scope: scope.to_owned(),
            chain: Vec::new(),
            known: HashMap::new(),
            ignore: default_patterns(),
        };
        let path = history.folder().join(CHAIN_FILE);
        let links = match fs::read_to_string(&path) {
            Ok(text) => parse_chain(&text)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(format!("cannot read {CHAIN_FILE}: {}", describe(&error))),
        };
        for link in links {
            let text = history.read(&link.file)?;
            if c4(text.as_bytes()) != link.c4 {
                return Err(format!("{} was changed after it was written", link.file));
            }
            history.learn(&link.file, &text)?;
            history.chain.push(link);
        }
        history.adopt_unlisted()?;
        Ok(history)
    }

    /// A crash between writing a manifest and listing it leaves FrameHarbor's
    /// own manifest out of the chain. It is complete, so it takes its place.
    fn adopt_unlisted(&mut self) -> Result<(), String> {
        let mut manifests = manifests_in(&self.folder());
        manifests.sort_unstable();
        for file in &manifests {
            if generation(file) != Some(self.chain.len() + 1) {
                continue;
            }
            let text = self.read(file)?;
            if written_by_us(&text) {
                self.learn(file, &text)?;
                self.chain.push(Link {
                    file: file.clone(),
                    c4: c4(text.as_bytes()),
                });
            }
        }
        if self.chain.is_empty() && !manifests.is_empty() {
            return Err(format!("{CHAIN_FILE} is missing"));
        }
        Ok(())
    }

    fn folder(&self) -> PathBuf {
        self.scope.join(HISTORY_FOLDER)
    }

    fn read(&self, file: &str) -> Result<String, String> {
        fs::read_to_string(self.folder().join(file))
            .map_err(|error| format!("cannot read {file}: {}", describe(&error)))
    }

    /// Takes in the hashes and ignore patterns of one manifest.
    fn learn(&mut self, file: &str, text: &str) -> Result<(), String> {
        let document = parse(text, "hashlist", MANIFEST_NAMESPACE)
            .map_err(|reason| format!("cannot read {file}: {reason}"))?;
        for node in document.root_element().children() {
            match node.tag_name().name() {
                "processinfo" => {
                    let patterns = node
                        .descendants()
                        .filter(|node| node.has_tag_name((MANIFEST_NAMESPACE, "pattern")))
                        .filter_map(|node| node.text());
                    for pattern in patterns {
                        if !self.ignore.iter().any(|known| known == pattern) {
                            self.ignore.push(pattern.to_owned());
                        }
                    }
                }
                "hashes" => node
                    .children()
                    .filter(|node| node.has_tag_name((MANIFEST_NAMESPACE, "hash")))
                    .for_each(|node| self.learn_file(node)),
                _ => {}
            }
        }
        Ok(())
    }

    fn learn_file(&mut self, node: Node<'_, '_>) {
        let Some(path) = child_text(node, "path") else {
            return;
        };
        if let Some(previous) = child_text(node, "previousPath")
            && let Some(hashes) = self.known.remove(previous)
        {
            self.known.insert(path.to_owned(), hashes);
        }
        for child in node.children() {
            // A failed hash describes a file that is not the original.
            if let Some(format) = Format::from_name(child.tag_name().name())
                && child.attribute("action") != Some("failed")
                && let Some(hash) = child.text()
            {
                self.known
                    .entry(path.to_owned())
                    .or_default()
                    .entry(format)
                    .or_insert_with(|| hash.trim().to_owned());
            }
        }
    }

    pub fn known(&self, path: &str) -> Option<&KnownHashes> {
        self.known.get(path)
    }

    pub fn ignore_patterns(&self) -> &[String] {
        &self.ignore
    }

    /// Matches the paths that this history leaves out.
    pub fn ignored(&self) -> Result<Gitignore, String> {
        let mut builder = GitignoreBuilder::new("");
        for pattern in &self.ignore {
            builder
                .add_line(None, pattern)
                .map_err(|_| format!("cannot use the ignore pattern {pattern}"))?;
        }
        builder
            .build()
            .map_err(|_| "cannot use the ignore patterns".to_owned())
    }

    /// Writes the next manifest and lists it in the chain file. Returns the
    /// path of the manifest.
    pub fn append(&self, manifest: &Manifest<'_>, started_at: &LocalTime) -> io::Result<PathBuf> {
        let folder = self.folder();
        if !folder.is_dir() {
            fs::create_dir(&folder)?;
            sync_directory(&self.scope)?;
        }
        let file = manifest_name(self.chain.len() + 1, &self.scope, started_at);
        let path = folder.join(&file);
        let text = xml::manifest(manifest);
        if path.exists() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        replace_file_durably(&path, text.as_bytes())?;

        let mut chain = self.chain.clone();
        chain.push(Link {
            file,
            c4: c4(text.as_bytes()),
        });
        replace_file_durably(&folder.join(CHAIN_FILE), xml::chain(&chain).as_bytes())?;
        Ok(path)
    }
}

/// What the standard leaves out, and what no ingest copies.
fn default_patterns() -> Vec<String> {
    let standard = [".DS_Store", "ascmhl", "ascmhl/"];
    let own = SYSTEM_ENTRIES.into_iter().chain(["._*"]);
    let mut patterns: Vec<String> = Vec::new();
    for pattern in standard.into_iter().chain(own) {
        if !patterns.iter().any(|known| known == pattern) {
            patterns.push(pattern.to_owned());
        }
    }
    patterns
}

/// `0001_A002R2EC_2026-05-13_141502Z.mhl`
fn manifest_name(generation: usize, scope: &Path, started_at: &LocalTime) -> String {
    // XML has no way to write a control character.
    let name = folder_name(scope).replace(char::is_control, "_");
    let name = &name[..name.floor_char_boundary(MAX_NAME_BYTES)];
    format!("{generation:04}_{name}_{}.mhl", started_at.utc_stamp())
}

fn manifests_in(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".mhl") && generation(name).is_some())
        .collect()
}

/// The number a manifest's name starts with. `None` for other files, such as
/// the `._` companions that macOS puts on FAT volumes.
fn generation(file: &str) -> Option<usize> {
    let digits = file.find(|c: char| !c.is_ascii_digit())?;
    (digits >= 4).then(|| file[..digits].parse().ok()).flatten()
}

fn written_by_us(manifest: &str) -> bool {
    parse(manifest, "hashlist", MANIFEST_NAMESPACE).is_ok_and(|document| {
        let mut nodes = document.descendants();
        nodes.any(|node| {
            node.has_tag_name((MANIFEST_NAMESPACE, "tool")) && node.text() == Some(TOOL)
        })
    })
}

fn parse_chain(text: &str) -> Result<Vec<Link>, String> {
    let invalid = |reason: &str| format!("cannot read {CHAIN_FILE}: {reason}");
    let document =
        parse(text, "ascmhldirectory", CHAIN_NAMESPACE).map_err(|reason| invalid(&reason))?;
    let lists = document
        .root_element()
        .children()
        .filter(|node| node.has_tag_name((CHAIN_NAMESPACE, "hashlist")));
    (1_usize..)
        .zip(lists)
        .map(|(number, node)| {
            if node.attribute("sequencenr").map(str::parse) != Some(Ok(number)) {
                return Err(invalid("its numbers are not in sequence"));
            }
            match (child_text(node, "path"), child_text(node, "c4")) {
                (Some(file), Some(c4)) => Ok(Link {
                    file: file.to_owned(),
                    c4: c4.trim().to_owned(),
                }),
                _ => Err(invalid("a manifest has no path or no C4 hash")),
            }
        })
        .collect()
}

fn parse<'a>(text: &'a str, root: &str, namespace: &str) -> Result<Document<'a>, String> {
    let document = Document::parse(text).map_err(|error| error.to_string())?;
    if document.root_element().has_tag_name((namespace, root)) {
        Ok(document)
    } else {
        Err("it is not an ASC MHL 2.0 file".to_owned())
    }
}

fn child_text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|child| child.tag_name().name() == name)?
        .text()
}
