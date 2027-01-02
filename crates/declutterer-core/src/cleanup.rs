//! Cleanup of ticked build output: what is confirmed, what is re-checked just
//! before removal, and what happened to each item.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver},
    },
    thread,
};

use crate::{
    build_output::{
        BuildOutputCandidate, BuildOutputDiscovery, BuildOutputEvidence, RecoveryEstimate,
        can_surface, class_for_path, is_database, matching_project_file_in_parent, path_is_within,
        same_path,
    },
    environment::{DriveSpace, Environment, ProtectedLocations},
    removal::{self, is_link},
    root::{display_path, has_cloud_only_ancestor},
    walker::{SystemWalker, Walker, WalkerItem},
};

/// How the user chose to remove the ticked items. Nothing is chosen for them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CleanupMode {
    /// Moves items to the Recycle Bin, with no permanent-delete fallback.
    MoveToRecycleBin,
    /// Bypasses the Recycle Bin. This is ordinary deletion, not secure erasure.
    PermanentDelete,
}

/// A ticked folder, as it stood when the user chose how to clean up.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CleanupItem {
    pub candidate: BuildOutputCandidate,
    /// Folders inside it that the user unticked to keep.
    pub preserved: Vec<PathBuf>,
}

impl CleanupItem {
    /// Whether cleaning this item would remove `path`.
    fn removes(&self, path: &Path) -> bool {
        path_is_within(path, &self.candidate.path)
            && !self.preserved.iter().any(|kept| path_is_within(path, kept))
    }
}

/// What both confirmations are about. It is fixed when the mode is chosen, so
/// only what was shown can be removed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CleanupSummary {
    pub mode: CleanupMode,
    pub items: Vec<CleanupItem>,
    /// What removing the items would free, counting shared bytes once.
    pub estimate: RecoveryEstimate,
    /// True if the scan did not read everything in its scope.
    pub partial_results: bool,
    /// Items that deleting also removes from the cloud and other devices.
    pub synced_items: Vec<PathBuf>,
}

#[derive(Debug)]
struct Request {
    summary: CleanupSummary,
    scan_root: PathBuf,
}

/// The confirmation for recycling, or the first of two for permanent deletion.
#[derive(Debug)]
pub struct FirstConfirmation(Request);

impl FirstConfirmation {
    pub(crate) fn new(scan_root: &Path, summary: CleanupSummary) -> Self {
        Self(Request {
            summary,
            scan_root: scan_root.to_path_buf(),
        })
    }

    pub fn summary(&self) -> &CleanupSummary {
        &self.0.summary
    }

    /// Advances to the final permanent-delete confirmation.
    ///
    /// # Panics
    /// Panics if this is a Recycle Bin request. Use `confirm_recycle` for it.
    pub fn confirm(self) -> FinalConfirmation {
        assert_eq!(self.0.summary.mode, CleanupMode::PermanentDelete);
        FinalConfirmation(self.0)
    }

    /// Approves a Recycle Bin move after its single confirmation.
    pub fn confirm_recycle(self) -> Option<ApprovedCleanup> {
        (self.0.summary.mode == CleanupMode::MoveToRecycleBin).then_some(ApprovedCleanup(self.0))
    }
}

/// The second confirmation: deletion cannot be undone.
#[derive(Debug)]
pub struct FinalConfirmation(Request);

impl FinalConfirmation {
    pub fn summary(&self) -> &CleanupSummary {
        &self.0.summary
    }

    pub fn confirm(self) -> ApprovedCleanup {
        ApprovedCleanup(self.0)
    }
}

/// The confirmations required for the chosen mode were given.
#[derive(Debug)]
pub struct ApprovedCleanup(Request);

/// Why nothing in an item was touched: it no longer passed a check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CleanupSkip {
    Missing,
    NotAFolder,
    NowALink,
    /// A folder above it changed, so the path leads somewhere else.
    Moved,
    /// Not a build-output folder inside the scanned folder.
    NotACandidate,
    ProjectFileGone,
    NewDatabase(PathBuf),
    CloudOnly(PathBuf),
    NowSynced,
    SyncStatusUnavailable,
    RecycleBinUnavailable(String),
    Protected,
    ToolManagedDisk(PathBuf),
    NotFullyRead(String),
    PreservedFolderChanged(PathBuf),
}

impl fmt::Display for CleanupSkip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("It is no longer there"),
            Self::NotAFolder => f.write_str("It is no longer a folder"),
            Self::NowALink => f.write_str("It is now a link"),
            Self::Moved => f.write_str("Its path now leads somewhere else"),
            Self::NotACandidate => {
                f.write_str("It is not a build-output folder inside the scanned folder")
            }
            Self::ProjectFileGone => {
                f.write_str("The matching project file is no longer beside it")
            }
            Self::NewDatabase(path) => {
                write!(f, "A database file has appeared: {}", display_path(path))
            }
            Self::CloudOnly(path) => {
                write!(f, "It now holds cloud-only content: {}", display_path(path))
            }
            Self::NowSynced => f.write_str(
                "It is now in a synced location, which the confirmation did not mention",
            ),
            Self::SyncStatusUnavailable => {
                f.write_str("Windows could not report registered sync roots")
            }
            Self::RecycleBinUnavailable(reason) => {
                write!(f, "The Recycle Bin is unavailable: {reason}")
            }
            Self::Protected => f.write_str("It now overlaps a protected location"),
            Self::ToolManagedDisk(path) => {
                write!(f, "It holds a tool-managed disk: {}", display_path(path))
            }
            Self::NotFullyRead(detail) => write!(f, "It could not be fully read: {detail}"),
            Self::PreservedFolderChanged(path) => write!(
                f,
                "A folder you chose to keep has moved or changed: {}",
                display_path(path)
            ),
        }
    }
}

/// Something approved for removal that is still there.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Leftover {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CleanupOutcome {
    /// All the approved content is gone. Kept folders, and the folders around
    /// them, remain.
    Removed,
    /// Some of it is gone, and the rest is listed.
    PartlyRemoved(Vec<Leftover>),
    /// Nothing was touched.
    Skipped(CleanupSkip),
    /// Nothing could be removed.
    Failed(Vec<Leftover>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemOutcome {
    pub path: PathBuf,
    pub outcome: CleanupOutcome,
    /// Links removed as links. What they lead to was not touched.
    pub removed_links: Vec<PathBuf>,
    /// Folders inside it that the user chose to keep.
    pub preserved: Vec<PathBuf>,
    /// The item's size when it was re-checked. None if it was skipped.
    pub checked_size: Option<RecoveryEstimate>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CleanupReport {
    pub items: Vec<ItemOutcome>,
    /// The drive's space, read again after the batch.
    pub space: Option<DriveSpace>,
}

#[derive(Debug)]
pub enum CleanupEvent {
    /// One item has been dealt with.
    Item(ItemOutcome),
    /// Always the last event.
    Finished(CleanupReport),
}

/// A cleanup running on a worker thread.
pub struct CleanupHandle {
    events: Receiver<CleanupEvent>,
}

impl CleanupHandle {
    /// Drains the events that have already arrived.
    pub fn try_iter(&self) -> impl Iterator<Item = CleanupEvent> + '_ {
        self.events.try_iter()
    }

    /// Yields events until the cleanup ends, waiting for each.
    pub fn iter(&self) -> impl Iterator<Item = CleanupEvent> + '_ {
        self.events.iter()
    }
}

pub(crate) fn start(environment: Arc<dyn Environment>, approved: ApprovedCleanup) -> CleanupHandle {
    let (events, receiver) = mpsc::channel();
    thread::spawn(move || {
        let Request { summary, scan_root } = approved.0;
        let items = summary
            .items
            .iter()
            .map(|item| {
                let outcome = clean(&environment, &scan_root, item, summary.mode);
                let _ = events.send(CleanupEvent::Item(outcome.clone()));
                outcome
            })
            .collect();
        // The scanned folder itself may be gone, so ask about what is left.
        let space = scan_root
            .ancestors()
            .find(|folder| folder.is_dir())
            .and_then(|folder| environment.drive_space(folder));
        let _ = events.send(CleanupEvent::Finished(CleanupReport { items, space }));
    });
    CleanupHandle { events: receiver }
}

/// Re-checks one item and, if it still passes, removes it.
fn clean(
    environment: &Arc<dyn Environment>,
    scan_root: &Path,
    item: &CleanupItem,
    mode: CleanupMode,
) -> ItemOutcome {
    let path = item.candidate.path.clone();
    let checked = match if mode == CleanupMode::MoveToRecycleBin {
        match environment.recycle_bin_status(&path) {
            crate::RecycleBinStatus::Available => check(environment, scan_root, item),
            crate::RecycleBinStatus::Unavailable(reason) => {
                Err(CleanupSkip::RecycleBinUnavailable(reason))
            }
        }
    } else {
        check(environment, scan_root, item)
    } {
        Ok(checked) => checked,
        Err(skip) => {
            return ItemOutcome {
                path,
                outcome: CleanupOutcome::Skipped(skip),
                preserved: item.preserved.clone(),
                removed_links: Vec::new(),
                checked_size: None,
            };
        }
    };
    let removal = removal::remove_folder(
        &path,
        &item.preserved,
        &checked.sync_roots,
        environment.as_ref(),
        mode,
    );
    let outcome = if removal.remaining.is_empty() {
        CleanupOutcome::Removed
    } else if removal.removed_any {
        CleanupOutcome::PartlyRemoved(removal.remaining)
    } else {
        CleanupOutcome::Failed(removal.remaining)
    };
    ItemOutcome {
        path,
        outcome,
        removed_links: removal.removed_links,
        preserved: item.preserved.clone(),
        checked_size: Some(checked.size),
    }
}

/// What the re-check of an item found.
struct Checked {
    size: RecoveryEstimate,
    sync_roots: Vec<PathBuf>,
}

/// Re-checks what the item was offered on. An error leaves the item alone.
fn check(
    environment: &Arc<dyn Environment>,
    scan_root: &Path,
    item: &CleanupItem,
) -> Result<Checked, CleanupSkip> {
    let candidate = &item.candidate;
    let path = &candidate.path;
    // Only build-output folders inside the scanned folder are ever removed.
    if !path_is_within(path, scan_root) || class_for_path(path) != Some(candidate.class) {
        return Err(CleanupSkip::NotACandidate);
    }
    // Asked first: opening a cloud-only placeholder could download it.
    if has_cloud_only_ancestor(path, environment.as_ref()) {
        return Err(CleanupSkip::CloudOnly(path.clone()));
    }
    let sync_roots = environment
        .sync_roots()
        .ok_or(CleanupSkip::SyncStatusUnavailable)?;
    check_folder(path, &sync_roots)?;
    for kept in &item.preserved {
        check_folder(kept, &sync_roots)
            .map_err(|_| CleanupSkip::PreservedFolderChanged(kept.clone()))?;
    }
    if !can_surface(path, scan_root, &environment.protected_locations()) {
        return Err(CleanupSkip::Protected);
    }
    if let Some(disk) = environment
        .tool_managed_disks(scan_root)
        .into_iter()
        .find(|disk| item.removes(&disk.path))
    {
        return Err(CleanupSkip::ToolManagedDisk(disk.path));
    }
    // The confirmation named synced items, not ones that have become synced.
    if !candidate.is_synced
        && sync_roots
            .iter()
            .any(|root| item.removes(root) || path_is_within(path, root))
    {
        return Err(CleanupSkip::NowSynced);
    }
    if matches!(candidate.evidence, BuildOutputEvidence::ProjectFile(_))
        && path
            .parent()
            .and_then(|parent| matching_project_file_in_parent(parent, candidate.class))
            .is_none()
    {
        return Err(CleanupSkip::ProjectFileGone);
    }
    let walker = SystemWalker::new(environment.clone(), sync_roots.clone());
    Ok(Checked {
        size: read_fully(&walker, item)?,
        sync_roots,
    })
}

/// The path must still be a real folder, reached the same way as when scanned.
fn check_folder(path: &Path, sync_roots: &[PathBuf]) -> Result<(), CleanupSkip> {
    let unread = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => CleanupSkip::Missing,
        _ => CleanupSkip::NotFullyRead(error.to_string()),
    };
    let metadata = fs::symlink_metadata(path).map_err(unread)?;
    if is_link(path, &metadata, sync_roots) {
        return Err(CleanupSkip::NowALink);
    }
    if !metadata.is_dir() {
        return Err(CleanupSkip::NotAFolder);
    }
    // A folder above may have become a link.
    if !same_path(&fs::canonicalize(path).map_err(unread)?, path) {
        return Err(CleanupSkip::Moved);
    }
    Ok(())
}

/// Reads all that would be removed, as the scan did, and measures it.
fn read_fully(walker: &impl Walker, item: &CleanupItem) -> Result<RecoveryEstimate, CleanupSkip> {
    let root = &item.candidate.path;
    let mut found = BuildOutputDiscovery::new(root, ProtectedLocations::default(), None);
    let mut failed = None;
    walker.walk(root, &AtomicBool::new(false), &mut |entry| {
        let problem = match entry {
            WalkerItem::File {
                path,
                logical_size,
                allocated_size,
                file_id,
                hard_link_count,
            } if item.removes(&path) => {
                let new_database = is_database(&path)
                    && !item
                        .candidate
                        .databases
                        .iter()
                        .any(|known| same_path(known, &path));
                if new_database {
                    Some(CleanupSkip::NewDatabase(path))
                } else {
                    found.visit_file(path, logical_size, allocated_size, file_id, hard_link_count);
                    None
                }
            }
            WalkerItem::CloudOnly { path } if item.removes(&path) => {
                Some(CleanupSkip::CloudOnly(path))
            }
            WalkerItem::Error { path, error } if item.removes(&path) => Some(
                CleanupSkip::NotFullyRead(format!("{}: {error}", display_path(&path))),
            ),
            _ => None,
        };
        failed = failed.take().or(problem);
    });
    if let Some(problem) = failed {
        return Err(problem);
    }
    let found = found.finish(false, &[]);
    Ok(found.recovery(&vec![true; found.len()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reports that one entry could not be read.
    struct Unreadable(PathBuf);

    impl Walker for Unreadable {
        fn walk(&self, _: &Path, _: &AtomicBool, visit: &mut dyn FnMut(WalkerItem)) -> bool {
            visit(WalkerItem::Error {
                path: self.0.clone(),
                error: io::Error::from(io::ErrorKind::PermissionDenied),
            });
            false
        }
    }

    #[test]
    fn an_unreadable_entry_fails_the_check_unless_it_is_being_kept() {
        // No such folder: nothing here touches the disk.
        let root = Path::new("no-such-folder").join("target");
        let mut found = BuildOutputDiscovery::new(&root, ProtectedLocations::default(), None);
        found.visit_file(root.join("file"), 1, Some(1), None, Some(1));
        let mut item = CleanupItem {
            candidate: found.finish(false, &[])[0].clone(),
            preserved: Vec::new(),
        };
        let walker = Unreadable(root.join("inner"));

        assert!(matches!(
            read_fully(&walker, &item),
            Err(CleanupSkip::NotFullyRead(_))
        ));
        item.preserved = vec![root.join("inner")];
        assert!(read_fully(&walker, &item).is_ok());
    }
}
