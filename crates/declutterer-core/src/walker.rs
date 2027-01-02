//! Filesystem traversal adapters. The scan layer depends on this interface,
//! rather than on a particular walker's entry and metadata types.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub(crate) trait Walker: Send + Sync {
    /// Visit entries under `root`. Returns whether the walk was cancelled.
    fn walk(&self, root: &Path, cancelled: &AtomicBool, visit: &mut dyn FnMut(WalkerItem)) -> bool;
}

pub(crate) struct SystemWalker {
    environment: std::sync::Arc<dyn crate::Environment>,
    #[cfg(windows)]
    sync_roots: Vec<PathBuf>,
}

impl SystemWalker {
    pub(crate) fn new(
        environment: std::sync::Arc<dyn crate::Environment>,
        sync_roots: Vec<PathBuf>,
    ) -> Self {
        #[cfg(not(windows))]
        let _ = &sync_roots;
        Self {
            environment,
            #[cfg(windows)]
            sync_roots,
        }
    }

    #[cfg(windows)]
    fn can_visit_reparse(&self, path: &Path) -> bool {
        can_visit_reparse(path, &self.sync_roots)
    }
}

pub(crate) enum WalkerItem {
    Folder {
        path: PathBuf,
        is_root: bool,
    },
    File {
        path: PathBuf,
        logical_size: u64,
        allocated_size: Option<u64>,
        file_id: Option<(u64, u64)>,
        hard_link_count: Option<u64>,
    },
    Link {
        path: PathBuf,
    },
    CloudOnly {
        path: PathBuf,
    },
    Error {
        path: PathBuf,
        error: io::Error,
    },
}

#[cfg(windows)]
impl Walker for SystemWalker {
    fn walk(&self, root: &Path, cancelled: &AtomicBool, visit: &mut dyn FnMut(WalkerItem)) -> bool {
        use dua_core::{FileAttributes, Options, Order, walk};
        use std::{sync::atomic::Ordering, thread};

        if self.environment.is_cloud_only(root, None) {
            visit(WalkerItem::CloudOnly {
                path: root.to_path_buf(),
            });
            return false;
        }
        let workers = thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1);
        let environment = self.environment.clone();
        let sync_roots = self.sync_roots.clone();
        let mut walker = walk(
            root,
            workers,
            Order::Completion,
            Options::default(),
            move |entry| {
                if entry.file_type.is_symlink() {
                    return false;
                }
                let Some(Ok(metadata)) = entry.metadata.as_ref() else {
                    return false;
                };
                let attributes = metadata.file_attributes();
                let path = entry.path();
                if environment.is_cloud_only(&path, Some(attributes.bits())) {
                    return false;
                }
                !attributes.contains(FileAttributes::REPARSE_POINT)
                    || can_visit_reparse(&path, &sync_roots)
            },
        );

        while let Some(item) = walker.next_cancellable(cancelled) {
            match item {
                Err(error) => visit(WalkerItem::Error {
                    path: error.path().unwrap_or(root).to_path_buf(),
                    error: io::Error::new(error.io_error().kind(), error.to_string()),
                }),
                Ok(entry) => {
                    let path = entry.path();
                    let is_root = entry.depth == 0;
                    if let Some(Ok(metadata)) = &entry.metadata
                        && self
                            .environment
                            .is_cloud_only(&path, Some(metadata.file_attributes().bits()))
                    {
                        visit(WalkerItem::CloudOnly { path });
                        continue;
                    }
                    if entry.file_type.is_symlink() {
                        visit(WalkerItem::Link { path });
                        continue;
                    }

                    let metadata = match entry.metadata {
                        Some(Ok(metadata)) => metadata,
                        Some(Err(error)) if entry.file_type.is_file() => {
                            if let Some((logical_size, file_id, hard_link_count)) =
                                fallback_file_metadata(&path)
                            {
                                visit(WalkerItem::File {
                                    path,
                                    logical_size,
                                    allocated_size: None,
                                    file_id,
                                    hard_link_count,
                                });
                            } else {
                                visit(WalkerItem::Error {
                                    path,
                                    error: io::Error::new(error.kind(), error.to_string()),
                                });
                            }
                            continue;
                        }
                        Some(Err(error)) => {
                            visit(WalkerItem::Error {
                                path,
                                error: io::Error::new(error.kind(), error.to_string()),
                            });
                            continue;
                        }
                        None => {
                            visit(WalkerItem::Error {
                                path,
                                error: io::Error::other("walker returned no filesystem metadata"),
                            });
                            continue;
                        }
                    };

                    if metadata
                        .file_attributes()
                        .contains(FileAttributes::REPARSE_POINT)
                        && !self.can_visit_reparse(&path)
                    {
                        visit(WalkerItem::Link { path });
                    } else if entry.file_type.is_dir() {
                        visit(WalkerItem::Folder { path, is_root });
                    } else if entry.file_type.is_file() {
                        let hard_link_count = hard_link_count(&path);
                        visit(WalkerItem::File {
                            path,
                            logical_size: metadata.len(),
                            allocated_size: Some(metadata.allocated_size()),
                            file_id: metadata.hard_link_id(),
                            hard_link_count,
                        });
                    }
                }
            }
        }

        cancelled.load(Ordering::Acquire)
    }
}

/// Admit only the Windows cloud reparse tags inside a registered sync root.
/// Unknown tags and failed attribute queries remain skipped.
#[cfg(windows)]
pub(crate) fn can_visit_reparse(path: &Path, sync_roots: &[PathBuf]) -> bool {
    sync_roots
        .iter()
        .any(|root| crate::build_output::path_is_within(path, root))
        && reparse_tag(path).is_some_and(is_cloud_tag)
}

#[cfg(windows)]
pub(crate) fn is_cloud_tag(tag: u32) -> bool {
    use windows::Win32::System::SystemServices::{IO_REPARSE_TAG_CLOUD, IO_REPARSE_TAG_CLOUD_MASK};
    tag & !IO_REPARSE_TAG_CLOUD_MASK == IO_REPARSE_TAG_CLOUD
}

#[cfg(windows)]
pub(crate) fn reparse_tag(path: &Path) -> Option<u32> {
    use std::{mem::size_of, os::windows::ffi::OsStrExt};
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            Storage::FileSystem::{
                CreateFileW, FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS,
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
                FILE_SHARE_READ, FILE_SHARE_WRITE, FileAttributeTagInfo,
                GetFileInformationByHandleEx, OPEN_EXISTING,
            },
        },
        core::PCWSTR,
    };

    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: the UTF-16 path is NUL-terminated. Open only the entry's
    // attributes, including for directories, without following its reparse point.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .ok()?;
    let mut information = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: the handle is valid and the output buffer has the stated size.
    let result = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileAttributeTagInfo,
            (&raw mut information).cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    // SAFETY: this function owns the handle returned by CreateFileW.
    let _ = unsafe { CloseHandle(handle) };
    result.ok().map(|()| information.ReparseTag)
}

#[cfg(windows)]
#[allow(clippy::type_complexity)]
fn fallback_file_metadata(path: &Path) -> Option<(u64, Option<(u64, u64)>, Option<u64>)> {
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    };

    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return None;
    }

    let information = file_information(path)?;
    if information.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_REPARSE_POINT.0)
        != 0
    {
        return None;
    }
    let file_index =
        u64::from(information.nFileIndexHigh) << 32 | u64::from(information.nFileIndexLow);
    let file_id =
        (file_index != 0).then_some((u64::from(information.dwVolumeSerialNumber), file_index));
    let logical_size =
        u64::from(information.nFileSizeHigh) << 32 | u64::from(information.nFileSizeLow);
    Some((
        logical_size,
        file_id,
        Some(u64::from(information.nNumberOfLinks)),
    ))
}

#[cfg(windows)]
fn hard_link_count(path: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;

    // The walker has already rejected links and cloud-only entries. A locally
    // resident cloud file can still carry a reparse point.
    let information = file_information(path)?;
    if information.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
        return None;
    }
    Some(u64::from(information.nNumberOfLinks))
}

#[cfg(windows)]
fn file_information(
    path: &Path,
) -> Option<windows::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::{
        Foundation::CloseHandle,
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            GetFileInformationByHandle, OPEN_EXISTING,
        },
    };
    use windows::core::PCWSTR;

    let path_wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // Open the file entry itself, without following a reparse point.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(path_wide.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .ok()?;
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let result = unsafe { GetFileInformationByHandle(handle, &mut information) };
    let _ = unsafe { CloseHandle(handle) };
    result.ok().map(|()| information)
}

#[cfg(not(windows))]
impl Walker for SystemWalker {
    fn walk(&self, root: &Path, cancelled: &AtomicBool, visit: &mut dyn FnMut(WalkerItem)) -> bool {
        use std::sync::atomic::Ordering;

        let mut pending_folders = vec![(root.to_path_buf(), true)];
        while let Some((folder, is_root)) = pending_folders.pop() {
            if cancelled.load(Ordering::Acquire) {
                return true;
            }
            if self.environment.is_cloud_only(&folder, None) {
                visit(WalkerItem::CloudOnly { path: folder });
                continue;
            }
            let entries = match fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) => {
                    visit(WalkerItem::Error {
                        path: folder,
                        error,
                    });
                    continue;
                }
            };
            visit(WalkerItem::Folder {
                path: folder.clone(),
                is_root,
            });
            for entry in entries {
                if cancelled.load(Ordering::Acquire) {
                    return true;
                }
                let path = match entry {
                    Ok(entry) => entry.path(),
                    Err(error) => {
                        visit(WalkerItem::Error {
                            path: folder.clone(),
                            error,
                        });
                        continue;
                    }
                };
                if self.environment.is_cloud_only(&path, None) {
                    visit(WalkerItem::CloudOnly { path });
                    continue;
                }
                let metadata = match fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(error) => {
                        visit(WalkerItem::Error { path, error });
                        continue;
                    }
                };
                let kind = metadata.file_type();
                if kind.is_symlink() {
                    visit(WalkerItem::Link { path });
                } else if metadata.is_dir() {
                    pending_folders.push((path, false));
                } else if metadata.is_file() {
                    visit(WalkerItem::File {
                        path,
                        logical_size: metadata.len(),
                        allocated_size: allocated_size(&metadata),
                        file_id: file_id(&metadata),
                        hard_link_count: hard_link_count(&metadata),
                    });
                }
            }
        }
        false
    }
}

#[cfg(all(not(windows), unix))]
fn allocated_size(metadata: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(metadata.blocks().saturating_mul(512))
}

#[cfg(all(not(windows), not(unix)))]
fn allocated_size(_metadata: &fs::Metadata) -> Option<u64> {
    None
}

#[cfg(all(not(windows), unix))]
fn file_id(metadata: &fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(all(not(windows), unix))]
fn hard_link_count(metadata: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(metadata.nlink())
}

#[cfg(all(not(windows), not(unix)))]
fn file_id(_metadata: &fs::Metadata) -> Option<(u64, u64)> {
    None
}

#[cfg(all(not(windows), not(unix)))]
fn hard_link_count(_metadata: &fs::Metadata) -> Option<u64> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::is_cloud_tag;
    use windows::Win32::System::SystemServices::{
        IO_REPARSE_TAG_CLOUD, IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK,
    };

    #[test]
    fn only_cloud_reparse_tags_are_accepted() {
        for variant in 0..16 {
            assert!(is_cloud_tag(IO_REPARSE_TAG_CLOUD | (variant << 12)));
        }
        assert!(!is_cloud_tag(IO_REPARSE_TAG_MOUNT_POINT));
        assert!(!is_cloud_tag(IO_REPARSE_TAG_SYMLINK));
        assert!(!is_cloud_tag(0));
    }
}
