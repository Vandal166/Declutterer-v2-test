use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryIter},
    },
    thread,
    time::{Duration, Instant},
};

/// Shortest gap between two progress events.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

/// What has been counted so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub files: u64,
    /// Readable folders inside the scanned folder, not counting the root.
    pub folders: u64,
    /// Logical size of readable files.
    pub bytes: u64,
}

/// The current stage of the scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanPhase {
    WalkingFolders,
}

impl ScanPhase {
    pub const fn description(self) -> &'static str {
        match self {
            Self::WalkingFolders => "Walking folders",
        }
    }
}

/// Live scan counters. `visited` includes the scan root and every entry found.
/// `processed` counts files counted and folders whose entries were enumerated.
/// `skipped` counts entries not read, including nested links skipped by design.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub phase: ScanPhase,
    pub visited: u64,
    pub processed: u64,
    pub skipped: u64,
    pub totals: Totals,
}

impl Default for ScanPhase {
    fn default() -> Self {
        Self::WalkingFolders
    }
}

/// Why an entry was not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// Nested links are intentionally not followed.
    Link,
    /// The current user could not access the path.
    Inaccessible(String),
    /// The path disappeared or changed type during the scan.
    Changed(String),
    /// The operating system reported another read error.
    Other(String),
    /// The scan was cancelled before this known folder could be read.
    Cancelled,
}

impl SkipReason {
    fn from_io(error: io::Error) -> Self {
        let detail = error.to_string();
        match error.kind() {
            io::ErrorKind::PermissionDenied => Self::Inaccessible(detail),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Self::Changed(detail),
            _ => Self::Other(detail),
        }
    }

    fn makes_scan_partial(&self) -> bool {
        !matches!(self, Self::Link)
    }
}

impl fmt::Display for SkipReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Link => formatter.write_str("Nested link skipped by design"),
            Self::Inaccessible(detail) => write!(formatter, "Inaccessible or locked: {detail}"),
            Self::Changed(detail) => write!(formatter, "Path changed or disappeared: {detail}"),
            Self::Other(detail) => write!(formatter, "Could not read: {detail}"),
            Self::Cancelled => formatter.write_str("Not scanned because the scan was cancelled"),
        }
    }
}

/// A path omitted from the scan, with the reason it was omitted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedPath {
    pub path: PathBuf,
    pub reason: SkipReason,
}

/// Whether the scan covered every readable path within its scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanStatus {
    Complete,
    Partial { cancelled: bool },
}

/// Final scan counters and the paths that were not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanResult {
    pub progress: ScanProgress,
    pub status: ScanStatus,
    pub skipped_paths: Vec<SkippedPath>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanEvent {
    /// Running counters while the scan goes on.
    Progress(ScanProgress),
    /// The final result, whether complete or partial. Always the last event.
    Finished(ScanResult),
}

/// A cancellation signal that can be shared with a running scan.
#[derive(Clone, Debug, Default)]
pub struct ScanControl {
    cancelled: Arc<AtomicBool>,
}

impl ScanControl {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

/// A running scan. Dropping it stops event delivery; call `cancel` to stop the
/// worker while retaining its final partial result.
pub struct ScanHandle {
    events: Receiver<ScanEvent>,
    control: ScanControl,
}

impl ScanHandle {
    pub fn cancel(&self) {
        self.control.cancel();
    }

    pub fn try_iter(&self) -> TryIter<'_, ScanEvent> {
        self.events.try_iter()
    }

    pub fn iter(&self) -> mpsc::Iter<'_, ScanEvent> {
        self.events.iter()
    }
}

impl Drop for ScanHandle {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

pub(crate) fn start(root: PathBuf, control: ScanControl) -> ScanHandle {
    let (events, receiver) = mpsc::channel();
    let worker_control = control.clone();
    thread::spawn(move || {
        let result = walk(root, &worker_control, &RealScanFs, &events);
        let _ = events.send(ScanEvent::Finished(result));
    });
    ScanHandle {
        events: receiver,
        control,
    }
}

trait ScanFs {
    fn read_dir(
        &self,
        path: &Path,
    ) -> io::Result<Box<dyn Iterator<Item = io::Result<PathBuf>> + Send>>;
    fn entry_info(&self, path: &Path) -> io::Result<EntryInfo>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EntryInfo {
    Link,
    Folder,
    File { bytes: u64 },
}

struct RealScanFs;

impl ScanFs for RealScanFs {
    fn read_dir(
        &self,
        path: &Path,
    ) -> io::Result<Box<dyn Iterator<Item = io::Result<PathBuf>> + Send>> {
        let metadata = fs::symlink_metadata(path)?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "the path is no longer an ordinary folder",
            ));
        }
        let entries = fs::read_dir(path)?;
        Ok(Box::new(
            entries.map(|entry| entry.map(|entry| entry.path())),
        ))
    }

    fn entry_info(&self, path: &Path) -> io::Result<EntryInfo> {
        let metadata = fs::symlink_metadata(path)?;
        let kind = metadata.file_type();
        Ok(if kind.is_symlink() {
            EntryInfo::Link
        } else if kind.is_dir() {
            EntryInfo::Folder
        } else {
            EntryInfo::File {
                bytes: metadata.len(),
            }
        })
    }
}

fn walk(
    root: PathBuf,
    control: &ScanControl,
    filesystem: &impl ScanFs,
    events: &Sender<ScanEvent>,
) -> ScanResult {
    let mut progress = ScanProgress {
        visited: 1,
        ..ScanProgress::default()
    };
    let mut skipped_paths = Vec::new();
    let mut last_progress = None;
    let mut pending = vec![(root, true)];
    let mut cancelled = false;

    send_progress(&progress, events, &mut last_progress);

    while let Some((folder, is_root)) = pending.pop() {
        if control.is_cancelled() {
            record_skip(
                &mut progress,
                &mut skipped_paths,
                folder,
                SkipReason::Cancelled,
            );
            while let Some((pending_folder, _)) = pending.pop() {
                record_skip(
                    &mut progress,
                    &mut skipped_paths,
                    pending_folder,
                    SkipReason::Cancelled,
                );
            }
            cancelled = true;
            break;
        }

        let entries = match filesystem.read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) => {
                record_io_skip(&mut progress, &mut skipped_paths, folder, error);
                send_progress(&progress, events, &mut last_progress);
                continue;
            }
        };

        let mut interrupted = false;
        let mut entries = entries;
        loop {
            if control.is_cancelled() {
                interrupted = true;
                cancelled = true;
                break;
            }
            let Some(entry) = entries.next() else {
                break;
            };

            match entry {
                Ok(path) => {
                    progress.visited += 1;
                    match filesystem.entry_info(&path) {
                        Ok(EntryInfo::Link) => {
                            record_skip(&mut progress, &mut skipped_paths, path, SkipReason::Link);
                        }
                        Ok(EntryInfo::Folder) => pending.push((path, false)),
                        Ok(EntryInfo::File { bytes }) => {
                            progress.processed += 1;
                            progress.totals.files += 1;
                            progress.totals.bytes += bytes;
                        }
                        Err(error) => {
                            record_io_skip(&mut progress, &mut skipped_paths, path, error)
                        }
                    }
                }
                Err(error) => {
                    // The iterator failed before it could provide the entry's name.
                    progress.visited += 1;
                    record_io_skip(&mut progress, &mut skipped_paths, folder.clone(), error);
                }
            }
            send_progress(&progress, events, &mut last_progress);
        }

        if interrupted {
            record_skip(
                &mut progress,
                &mut skipped_paths,
                folder,
                SkipReason::Cancelled,
            );
            while let Some((pending_folder, _)) = pending.pop() {
                record_skip(
                    &mut progress,
                    &mut skipped_paths,
                    pending_folder,
                    SkipReason::Cancelled,
                );
            }
            break;
        }

        progress.processed += 1;
        if !is_root {
            progress.totals.folders += 1;
        }
        send_progress(&progress, events, &mut last_progress);
    }

    let has_read_failure = skipped_paths
        .iter()
        .any(|skipped| skipped.reason.makes_scan_partial());
    let status = if cancelled || has_read_failure {
        ScanStatus::Partial { cancelled }
    } else {
        ScanStatus::Complete
    };

    ScanResult {
        progress,
        status,
        skipped_paths,
    }
}

fn record_io_skip(
    progress: &mut ScanProgress,
    skipped_paths: &mut Vec<SkippedPath>,
    path: PathBuf,
    error: io::Error,
) {
    record_skip(progress, skipped_paths, path, SkipReason::from_io(error));
}

fn record_skip(
    progress: &mut ScanProgress,
    skipped_paths: &mut Vec<SkippedPath>,
    path: PathBuf,
    reason: SkipReason,
) {
    progress.skipped += 1;
    skipped_paths.push(SkippedPath { path, reason });
}

fn send_progress(
    progress: &ScanProgress,
    events: &Sender<ScanEvent>,
    last_progress: &mut Option<Instant>,
) {
    if last_progress.is_none_or(|sent| sent.elapsed() >= PROGRESS_INTERVAL) {
        if events.send(ScanEvent::Progress(*progress)).is_ok() {
            *last_progress = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashMap, sync::atomic::AtomicUsize};

    struct FakeScanFs {
        directories: HashMap<PathBuf, Vec<PathBuf>>,
        files: HashMap<PathBuf, u64>,
        blocked: Vec<PathBuf>,
        links: Vec<PathBuf>,
        control_to_cancel_after_first_entry: Option<ScanControl>,
        read_count: AtomicUsize,
    }

    impl FakeScanFs {
        fn new() -> Self {
            Self {
                directories: HashMap::new(),
                files: HashMap::new(),
                blocked: Vec::new(),
                links: Vec::new(),
                control_to_cancel_after_first_entry: None,
                read_count: AtomicUsize::new(0),
            }
        }

        fn add_folder(&mut self, path: &Path, entries: &[&str]) {
            self.directories.insert(
                path.to_path_buf(),
                entries.iter().map(|name| path.join(name)).collect(),
            );
        }
    }

    impl ScanFs for FakeScanFs {
        fn read_dir(
            &self,
            path: &Path,
        ) -> io::Result<Box<dyn Iterator<Item = io::Result<PathBuf>> + Send>> {
            if self.blocked.iter().any(|blocked| blocked == path) {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            let entries = self
                .directories
                .get(path)
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?
                .clone();
            let should_cancel = self
                .control_to_cancel_after_first_entry
                .clone()
                .filter(|_| self.read_count.fetch_add(1, Ordering::Relaxed) == 0);
            Ok(Box::new(CancelAfterFirst {
                entries: entries.into_iter(),
                control: should_cancel,
            }))
        }

        fn entry_info(&self, path: &Path) -> io::Result<EntryInfo> {
            if self.links.iter().any(|link| link == path) {
                return Ok(EntryInfo::Link);
            }
            if self.directories.contains_key(path) || self.blocked.iter().any(|p| p == path) {
                Ok(EntryInfo::Folder)
            } else if self.files.contains_key(path) {
                Ok(EntryInfo::File {
                    bytes: self.files[path],
                })
            } else {
                Err(io::Error::from(io::ErrorKind::NotFound))
            }
        }
    }

    struct CancelAfterFirst {
        entries: std::vec::IntoIter<PathBuf>,
        control: Option<ScanControl>,
    }

    impl Iterator for CancelAfterFirst {
        type Item = io::Result<PathBuf>;

        fn next(&mut self) -> Option<Self::Item> {
            let entry = self.entries.next()?;
            if let Some(control) = self.control.take() {
                control.cancel();
            }
            Some(Ok(entry))
        }
    }

    fn collect_scan(root: PathBuf, control: &ScanControl, filesystem: &impl ScanFs) -> ScanResult {
        let (sender, receiver) = mpsc::channel();
        let result = walk(root, control, filesystem, &sender);
        drop(sender);
        let events: Vec<_> = receiver.into_iter().collect();
        assert!(matches!(events.last(), Some(ScanEvent::Progress(_))));
        result
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_skipped_and_other_paths_are_scanned() {
        let root = PathBuf::from("fixture");
        let blocked = root.join("blocked");
        let readable_file = root.join("readable.bin");
        let mut filesystem = FakeScanFs::new();
        filesystem.add_folder(&root, &["blocked", "readable.bin"]);
        filesystem.blocked.push(blocked.clone());
        filesystem.files.insert(readable_file, 17);

        let result = collect_scan(root, &ScanControl::new(), &filesystem);

        assert_eq!(result.status, ScanStatus::Partial { cancelled: false });
        assert_eq!(result.progress.totals.files, 1);
        assert_eq!(result.progress.totals.bytes, 17);
        assert_eq!(result.progress.visited, 3);
        assert_eq!(result.progress.processed, 2);
        assert_eq!(result.progress.skipped, 1);
        assert_eq!(result.skipped_paths.len(), 1);
        assert_eq!(result.skipped_paths[0].path, blocked);
        assert!(matches!(
            &result.skipped_paths[0].reason,
            SkipReason::Inaccessible(_)
        ));
    }

    #[test]
    fn cancellation_keeps_work_already_processed_and_marks_results_partial() {
        let root = PathBuf::from("fixture");
        let first_file = root.join("first.bin");
        let second_file = root.join("second.bin");
        let control = ScanControl::new();
        let mut filesystem = FakeScanFs::new();
        filesystem.add_folder(&root, &["first.bin", "second.bin"]);
        filesystem.files.insert(first_file, 10);
        filesystem.files.insert(second_file, 20);
        filesystem.control_to_cancel_after_first_entry = Some(control.clone());

        let result = collect_scan(root, &control, &filesystem);

        assert_eq!(result.status, ScanStatus::Partial { cancelled: true });
        assert_eq!(result.progress.totals.files, 1);
        assert_eq!(result.progress.totals.bytes, 10);
        assert!(
            result
                .skipped_paths
                .iter()
                .any(|skipped| { skipped.reason == SkipReason::Cancelled })
        );
    }

    #[test]
    fn a_path_that_changes_during_the_scan_is_reported_and_does_not_stop_siblings() {
        let root = PathBuf::from("fixture");
        let vanished = root.join("vanished.bin");
        let readable_file = root.join("readable.bin");
        let mut filesystem = FakeScanFs::new();
        filesystem.add_folder(&root, &["vanished.bin", "readable.bin"]);
        filesystem.files.insert(readable_file, 9);

        let result = collect_scan(root, &ScanControl::new(), &filesystem);

        assert_eq!(result.status, ScanStatus::Partial { cancelled: false });
        assert_eq!(result.progress.totals.files, 1);
        assert_eq!(result.progress.skipped, 1);
        assert_eq!(result.skipped_paths[0].path, vanished);
        assert!(matches!(
            &result.skipped_paths[0].reason,
            SkipReason::Changed(_)
        ));
    }

    #[test]
    fn a_link_skipped_by_design_does_not_make_the_scan_partial() {
        let root = PathBuf::from("fixture");
        let link = root.join("link");
        let file = root.join("file.bin");
        let mut filesystem = FakeScanFs::new();
        filesystem.add_folder(&root, &["link", "file.bin"]);
        filesystem.links.push(link.clone());
        filesystem.files.insert(file, 8);

        let result = collect_scan(root, &ScanControl::new(), &filesystem);

        assert_eq!(result.status, ScanStatus::Complete);
        assert_eq!(result.progress.skipped, 1);
        assert_eq!(result.progress.totals.files, 1);
        assert_eq!(result.skipped_paths[0].path, link);
        assert_eq!(result.skipped_paths[0].reason, SkipReason::Link);
    }
}
