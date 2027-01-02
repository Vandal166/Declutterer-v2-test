//! The only code in the core that removes anything from disk.
//!
//! Links are removed as links and never followed. Every removal is first
//! offered to `Environment::permits_removal`, and a folder is only ever removed
//! once it is empty.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    CleanupMode, Environment, RecycleBinStatus,
    build_output::{path_is_within, same_path},
    cleanup::Leftover,
};

/// What removing one folder did.
#[derive(Default)]
pub(crate) struct Removal {
    pub(crate) removed_any: bool,
    pub(crate) removed_links: Vec<PathBuf>,
    pub(crate) remaining: Vec<Leftover>,
}

/// Removes `folder` and what it holds, apart from the `preserved` folders and
/// the folders around them.
pub(crate) fn remove_folder(
    folder: &Path,
    preserved: &[PathBuf],
    sync_roots: &[PathBuf],
    environment: &dyn Environment,
    mode: CleanupMode,
) -> Removal {
    let mut remover = Remover {
        preserved,
        sync_roots,
        environment,
        mode,
        removal: Removal::default(),
    };
    remover.folder(folder);
    remover.removal
}

/// Whether an entry must be treated as itself and never looked into: a symlink,
/// junction or mounted folder, or on Windows any other reparse point that is not
/// a cloud file or folder in a registered sync root. The scan follows this rule.
pub(crate) fn is_link(path: &Path, metadata: &fs::Metadata, sync_roots: &[PathBuf]) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return !crate::walker::can_visit_reparse(path, sync_roots);
        }
    }
    #[cfg(not(windows))]
    let _ = (path, sync_roots);
    metadata.file_type().is_symlink()
}

struct Remover<'a> {
    preserved: &'a [PathBuf],
    sync_roots: &'a [PathBuf],
    environment: &'a dyn Environment,
    mode: CleanupMode,
    removal: Removal,
}

impl Remover<'_> {
    /// Removes a folder and what it holds. Returns false if any of it stays.
    fn folder(&mut self, folder: &Path) -> bool {
        // Keep a complete folder together in the bin. Split only where the
        // user explicitly kept a nested folder.
        if self.mode == CleanupMode::MoveToRecycleBin
            && !self
                .preserved
                .iter()
                .any(|kept| path_is_within(kept, folder))
        {
            let mut links = Vec::new();
            if let Err((path, reason)) = self.inspect(folder, &mut links) {
                return self.leave(&path, reason);
            }
            if self.remove(folder, remove_empty_folder) {
                self.removal.removed_links.extend(links);
                return true;
            }
            return false;
        }
        // Held until the contents have been dealt with.
        let held = match hold(folder, self.sync_roots) {
            Ok(held) => held,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return true,
            Err(error) => return self.leave(folder, error),
        };
        let entries = fs::read_dir(folder).and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<io::Result<Vec<_>>>()
        });
        let entries = match entries {
            Ok(entries) => entries,
            Err(error) => return self.leave(folder, error),
        };
        let mut emptied = true;
        for entry in entries {
            // Every entry is tried, so one failure does not stop the rest.
            emptied &= self.entry(&entry);
        }
        drop(held);
        emptied && self.remove(folder, remove_empty_folder)
    }

    /// Check a folder without following links before moving it as one item.
    fn inspect(&self, folder: &Path, links: &mut Vec<PathBuf>) -> Result<(), (PathBuf, String)> {
        let error_at = |path: &Path, error: io::Error| (path.to_path_buf(), error.to_string());
        let _held = hold(folder, self.sync_roots).map_err(|error| error_at(folder, error))?;
        for entry in fs::read_dir(folder).map_err(|error| error_at(folder, error))? {
            let path = entry.map_err(|error| error_at(folder, error))?.path();
            let metadata = fs::symlink_metadata(&path).map_err(|error| error_at(&path, error))?;
            if !self.environment.permits_removal(&path) {
                return Err((path, "Removing it was not permitted".into()));
            }
            if self.environment.is_cloud_only(&path, attributes(&metadata)) {
                return Err((path, "It is cloud-only".into()));
            }
            if is_link(&path, &metadata, self.sync_roots) {
                links.push(path);
            } else if metadata.is_dir() {
                self.inspect(&path, links)?;
            }
        }
        Ok(())
    }

    /// Returns false if `path`, or anything inside it, stays.
    fn entry(&mut self, path: &Path) -> bool {
        if self.preserved.iter().any(|kept| same_path(kept, path)) {
            // Kept on purpose, so not a leftover.
            return false;
        }
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return true,
            Err(error) => return self.leave(path, error),
        };
        // Deleting a placeholder would delete the file from the cloud.
        if self.environment.is_cloud_only(path, attributes(&metadata)) {
            return self.leave(path, "It is cloud-only");
        }
        if is_link(path, &metadata, self.sync_roots) {
            // Each of these removes the link itself, never what it leads to.
            let removed = if is_folder_link(&metadata) {
                self.remove(path, |path| fs::remove_dir(path))
            } else {
                self.remove(path, |path| fs::remove_file(path))
            };
            if removed {
                self.removal.removed_links.push(path.to_path_buf());
            }
            return removed;
        }
        if metadata.is_dir() {
            self.folder(path)
        } else {
            self.remove(path, |path| fs::remove_file(path))
        }
    }

    /// Every removal goes through here.
    fn remove(&mut self, path: &Path, how: fn(&Path) -> io::Result<()>) -> bool {
        if !self.environment.permits_removal(path) {
            return self.leave(path, "Removing it was not permitted");
        }
        let result = match self.mode {
            CleanupMode::PermanentDelete => how(path),
            CleanupMode::MoveToRecycleBin => match self.environment.recycle_bin_status(path) {
                RecycleBinStatus::Available => self.environment.move_to_recycle_bin(path),
                RecycleBinStatus::Unavailable(reason) => Err(io::Error::other(reason)),
            },
        };
        match result {
            Ok(()) => {
                self.removal.removed_any = true;
                true
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => true,
            Err(error) => self.leave(path, error),
        }
    }

    fn leave(&mut self, path: &Path, reason: impl ToString) -> bool {
        self.removal.remaining.push(Leftover {
            path: path.to_path_buf(),
            reason: reason.to_string(),
        });
        false
    }
}

fn require_real_folder(
    folder: &Path,
    metadata: &fs::Metadata,
    sync_roots: &[PathBuf],
) -> io::Result<()> {
    if metadata.is_dir() && !is_link(folder, metadata, sync_roots) {
        Ok(())
    } else {
        Err(io::Error::other("It is no longer a folder"))
    }
}

/// Holds a real folder open while its contents are removed. Sharing neither
/// writing nor deleting stops anyone renaming it, or swapping a junction in.
#[cfg(windows)]
fn hold(folder: &Path, sync_roots: &[PathBuf]) -> io::Result<Option<fs::File>> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    };

    let handle = fs::OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY.0 | FILE_READ_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0)
        // Opens a folder, and a junction itself rather than its target.
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(folder)?;
    // Asked of the open handle, so it answers for the folder being held.
    require_real_folder(folder, &handle.metadata()?, sync_roots)?;
    Ok(Some(handle))
}

/// Only the tests remove anything outside Windows, so there is nothing to hold.
#[cfg(not(windows))]
fn hold(folder: &Path, sync_roots: &[PathBuf]) -> io::Result<Option<fs::File>> {
    require_real_folder(folder, &fs::symlink_metadata(folder)?, sync_roots)?;
    Ok(None)
}

/// Removes a folder only if it is empty. Windows refuses one marked read-only.
#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)]
fn remove_empty_folder(folder: &Path) -> io::Result<()> {
    let refused = match fs::remove_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => error,
        result => return result,
    };
    let mut permissions = fs::symlink_metadata(folder)?.permissions();
    if !permissions.readonly() {
        return Err(refused);
    }
    permissions.set_readonly(false);
    fs::set_permissions(folder, permissions)?;
    fs::remove_dir(folder)
}

/// Removes a folder only if it is empty.
#[cfg(not(windows))]
fn remove_empty_folder(folder: &Path) -> io::Result<()> {
    fs::remove_dir(folder)
}

#[cfg(windows)]
fn attributes(metadata: &fs::Metadata) -> Option<u32> {
    use std::os::windows::fs::MetadataExt;
    Some(metadata.file_attributes())
}

#[cfg(not(windows))]
fn attributes(_metadata: &fs::Metadata) -> Option<u32> {
    None
}

/// Windows removes a junction or a link to a folder as it would a folder.
#[cfg(windows)]
fn is_folder_link(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
    metadata.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0
}

#[cfg(not(windows))]
fn is_folder_link(_metadata: &fs::Metadata) -> bool {
    false
}
