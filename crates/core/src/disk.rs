//! The file system calls that copying and verification depend on.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rustix::fs::{CWD, RenameFlags};
use rustix::io::Errno;

/// `MNT_RDONLY` from `<sys/mount.h>`.
const READ_ONLY_FLAG: u32 = 0x1;

#[derive(Debug, Clone)]
pub(crate) struct Volume {
    pub mount_point: PathBuf,
    pub filesystem: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub block_bytes: u64,
    pub read_only: bool,
}

impl Volume {
    pub fn containing(path: &Path) -> io::Result<Self> {
        let stat = rustix::fs::statfs(path)?;
        let block_bytes = u64::from(stat.f_bsize);
        Ok(Self {
            mount_point: PathBuf::from(std::ffi::OsStr::from_bytes(&c_bytes(&stat.f_mntonname))),
            filesystem: String::from_utf8_lossy(&c_bytes(&stat.f_fstypename)).to_lowercase(),
            total_bytes: stat.f_blocks * block_bytes,
            free_bytes: stat.f_bavail * block_bytes,
            block_bytes: block_bytes.max(1),
            read_only: stat.f_flags & READ_ONLY_FLAG != 0,
        })
    }

    /// The volume's name for messages, or `None` for the startup disk, whose
    /// mount point (`/System/Volumes/Data`) means nothing to most people.
    pub fn name(&self) -> Option<&str> {
        self.mount_point
            .strip_prefix("/Volumes")
            .ok()
            .and_then(Path::to_str)
            .filter(|name| !name.is_empty())
    }

    /// FAT stores modification times in steps of two seconds.
    pub fn seconds_per_timestamp(&self) -> i64 {
        if self.filesystem == "msdos" { 2 } else { 1 }
    }
}

fn c_bytes(field: &[std::ffi::c_char]) -> Vec<u8> {
    field
        .iter()
        .map(|&unit| unit.cast_unsigned())
        .take_while(|&unit| unit != 0)
        .collect()
}

/// Device and inode: equal for two spellings of the same path, whatever the
/// case, normalisation or symlinks.
pub(crate) fn identity(path: &Path) -> io::Result<(u64, u64)> {
    let metadata = fs::metadata(path)?;
    Ok((metadata.dev(), metadata.ino()))
}

/// Opens a file whose reads neither fill the page cache nor evict anything
/// from it.
pub(crate) fn open_uncached(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    bypass_page_cache(&file);
    Ok(file)
}

/// Creates a new file whose writes bypass the page cache.
///
/// This is what makes read-back verification honest: macOS serves an
/// `F_NOCACHE` read from memory when the pages are already resident, so the
/// written pages must never become resident in the first place.
pub(crate) fn create_uncached(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().write(true).create_new(true).open(path)?;
    bypass_page_cache(&file);
    Ok(file)
}

fn bypass_page_cache(file: &File) {
    // Advisory: some network file systems refuse it, and the copy is still
    // correct without it.
    let _ = rustix::fs::fcntl_nocache(file, true);
}

/// Renames without ever replacing `to`. Fails with `AlreadyExists` if it is
/// taken.
///
/// exFAT, FAT and some network file systems have no atomic exclusive rename.
/// There the name is reserved by creating it with `O_EXCL`, and the rename
/// replaces that empty placeholder. No other program's file can be at `to` at
/// that point. A crash between the two calls leaves an empty file behind.
pub(crate) fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    match rustix::fs::renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Err(Errno::NOTSUP | Errno::OPNOTSUPP | Errno::INVAL | Errno::NOSYS) => {
            rename_onto_placeholder(from, to)
        }
        result => Ok(result?),
    }
}

fn rename_onto_placeholder(from: &Path, to: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).create_new(true).open(to)?;
    fs::rename(from, to).inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

/// Hands a file's data to the drive. The drive may still hold it in its own
/// write cache, which `flush_drive` empties once per job.
pub(crate) fn sync(file: &File) -> io::Result<()> {
    Ok(rustix::fs::fsync(file)?)
}

pub(crate) fn sync_directory(path: &Path) -> io::Result<()> {
    match rustix::fs::fsync(File::open(path)?) {
        Err(Errno::NOTSUP | Errno::OPNOTSUPP | Errno::INVAL) => Ok(()),
        result => Ok(result?),
    }
}

/// Forces everything written to the file's volume so far onto stable storage.
fn flush_drive(file: &File) -> io::Result<()> {
    match rustix::fs::fcntl_fullfsync(file) {
        Err(Errno::NOTSUP | Errno::OPNOTSUPP | Errno::INVAL | Errno::NOTTY) => sync(file),
        result => Ok(result?),
    }
}

/// Replaces one of FrameHarbor's own files, so that readers see the old or the
/// new content and never a mixture.
pub(crate) fn replace_file(path: &Path, content: &[u8]) -> io::Result<()> {
    replace(path, content, |_| Ok(()))
}

/// Like [`replace_file`], and flushes the drive's write cache before the new
/// content becomes visible.
pub(crate) fn replace_file_durably(path: &Path, content: &[u8]) -> io::Result<()> {
    replace(path, content, flush_drive)?;
    path.parent().map_or(Ok(()), sync_directory)
}

fn replace(
    path: &Path,
    content: &[u8],
    before_rename: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    let write = || {
        let mut file = File::create(&temporary)?;
        file.write_all(content)?;
        before_rename(&file)?;
        fs::rename(&temporary, path)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_rename_strategies_refuse_to_replace() {
        type Rename = fn(&Path, &Path) -> io::Result<()>;
        let strategies: [Rename; 2] = [rename_no_replace, rename_onto_placeholder];
        for rename in strategies {
            let folder = tempfile::tempdir().unwrap();
            let (from, to) = (folder.path().join("from"), folder.path().join("to"));
            fs::write(&from, "new").unwrap();
            fs::write(&to, "old").unwrap();

            let error = rename(&from, &to).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read_to_string(&to).unwrap(), "old");
            assert_eq!(fs::read_to_string(&from).unwrap(), "new");

            fs::remove_file(&to).unwrap();
            rename(&from, &to).unwrap();
            assert_eq!(fs::read_to_string(&to).unwrap(), "new");
            assert!(!from.exists());
        }
    }

    #[test]
    fn a_failed_placeholder_rename_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let to = folder.path().join("to");
        assert!(rename_onto_placeholder(&folder.path().join("missing"), &to).is_err());
        assert!(!to.exists());
    }

    #[test]
    fn volume_describes_the_startup_disk() {
        let volume = Volume::containing(Path::new("/")).unwrap();
        assert_eq!(volume.mount_point, Path::new("/"));
        assert_eq!(volume.filesystem, "apfs");
        assert!(volume.read_only);
        assert_eq!(volume.name(), None);
    }
}
