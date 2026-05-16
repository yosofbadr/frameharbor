use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::disk::{create_uncached, rename_no_replace, sync_directory};
use crate::job::JobId;
use crate::plan::candidates;
use crate::scan::split_path;
use crate::store::Store;

/// A destination folder as the copying threads use it.
pub(super) struct Destination<'a> {
    root: &'a Path,
    store: &'a Store,
    job: &'a JobId,
    /// Folders that exist and are free of leftovers from crashed jobs.
    prepared: Mutex<BTreeSet<PathBuf>>,
}

impl<'a> Destination<'a> {
    pub fn new(root: &'a Path, store: &'a Store, job: &'a JobId) -> Self {
        Self {
            root,
            store,
            job,
            prepared: Mutex::default(),
        }
    }

    /// Creates the temporary file for a copy that will end up at `to`.
    pub fn create_partial(&self, to: &str) -> io::Result<(File, Partial)> {
        let (folder, name) = split_path(to);
        let folder = self.root.join(folder);
        self.prepare(&folder)?;
        // Names that differ only in Unicode form are one name to APFS, and two
        // such files can be in progress at once.
        for name in candidates("", name) {
            let path = folder.join(self.job.partial_name(&name));
            match create_uncached(&path) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                result => {
                    return Ok((
                        result?,
                        Partial {
                            path,
                            placed: false,
                        },
                    ));
                }
            }
        }
        unreachable!("candidates never end")
    }

    /// Moves a finished file to `to`, or to the next free name if something
    /// has taken that one since the plan was made. Returns the final path.
    pub fn place(&self, mut partial: Partial, to: &str, source_name: &str) -> io::Result<String> {
        let folder = split_path(to).0;
        for to in candidates(folder, source_name).skip_while(|candidate| candidate != to) {
            match rename_no_replace(&partial.path, &self.root.join(&to)) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                result => {
                    result?;
                    partial.placed = true;
                    return Ok(to);
                }
            }
        }
        unreachable!("candidates never end")
    }

    fn prepare(&self, folder: &Path) -> io::Result<()> {
        let mut prepared = self.prepared.lock().expect("preparing never panics");
        if !prepared.contains(folder) {
            fs::create_dir_all(folder)?;
            self.remove_stale_partials(folder)?;
            prepared.insert(folder.to_owned());
        }
        Ok(())
    }

    fn remove_stale_partials(&self, folder: &Path) -> io::Result<()> {
        let mut partials = Vec::new();
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            if let Some(owner) = entry.file_name().to_str().and_then(JobId::of_partial) {
                partials.push((entry.path(), owner));
            }
        }
        if partials.is_empty() {
            return Ok(());
        }
        // Without the list of running jobs, any of them could be in use.
        let Ok(running) = self.store.running_jobs() else {
            return Ok(());
        };
        for (path, owner) in partials {
            if running.jobs.iter().all(|job| job.job_id != owner) {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    /// Makes the new directory entries survive a power cut.
    pub fn sync_folders(&self) -> io::Result<()> {
        let prepared = self.prepared.lock().expect("preparing never panics");
        // The parent holds the entry of the destination folder itself.
        let top = self.root.parent().unwrap_or(self.root);
        let folders: BTreeSet<&Path> = prepared
            .iter()
            .flat_map(|folder| folder.ancestors())
            .filter(|folder| folder.starts_with(top))
            .collect();
        folders.into_iter().try_for_each(sync_directory)
    }
}

/// A temporary file. Dropping it deletes the file unless it was placed.
pub(super) struct Partial {
    path: PathBuf,
    placed: bool,
}

impl Partial {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.placed {
            let _ = fs::remove_file(&self.path);
        }
    }
}
