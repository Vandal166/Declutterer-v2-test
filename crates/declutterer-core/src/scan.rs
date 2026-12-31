use std::{
    collections::HashSet,
    fmt, io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use crate::{
    build_output::{BuildOutputDiscovery, BuildOutputs},
    elevation::ElevationAvailability,
    environment::{Environment, ProtectedLocations},
    tool_managed::ToolManagedDisk,
    walker::{SystemWalker, Walker, WalkerItem},
};

/// Shortest gap between two progress events.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

/// Shortest gap between two candidate lists. Each holds every candidate, so
/// they are sent less often than the counters.
const LIST_INTERVAL: Duration = Duration::from_millis(250);

/// What has been counted so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// File names encountered, including hard-link aliases.
    pub files: u64,
    /// Distinct stored files. Names without a file identity are kept distinct.
    pub unique_files: u64,
    /// Additional names that refer to a stored file already counted.
    pub hard_link_aliases: u64,
    /// Readable folders inside the scanned folder, not counting the root.
    pub folders: u64,
    /// Allocated size estimate, using logical size for files with no allocation value.
    pub bytes: u64,
    /// Logical size of distinct stored files.
    pub logical_bytes: u64,
    /// True when at least one file used logical size as an approximate fallback.
    pub approximate_size: bool,
    /// True when a file's allocated and logical sizes differ.
    pub logical_size_differs: bool,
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

/// Live scan counters. `visited` counts entries and paths reported by the walker.
/// `processed` counts files with a size and folders accepted by the walker.
/// `skipped` counts entries not read, including nested links and reparse points.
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
    /// Nested links and reparse points are intentionally not followed.
    Link,
    /// Cloud-only entries are never opened or enumerated.
    CloudOnly,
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
        !matches!(self, Self::Link | Self::CloudOnly)
    }
}

impl fmt::Display for SkipReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Link => formatter.write_str("Nested link or reparse point skipped by design"),
            Self::CloudOnly => {
                formatter.write_str("Cloud-only placeholder skipped to avoid downloading")
            }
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
    pub build_outputs: BuildOutputs,
    /// Information only, including disks outside the scan root on the same drive.
    pub tool_managed_disks: Vec<ToolManagedDisk>,
}

impl ScanResult {
    /// An administrator rescan is useful only for access failures and must keep
    /// the current account. A cancelled scan alone does not qualify.
    pub fn offers_administrator_rescan(&self, elevation: ElevationAvailability) -> bool {
        matches!(self.status, ScanStatus::Partial { .. })
            && elevation == ElevationAvailability::SameAccount
            && self
                .skipped_paths
                .iter()
                .any(|skipped| matches!(skipped.reason, SkipReason::Inaccessible(_)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanEvent {
    /// Running counters while the scan goes on.
    Progress(ScanProgress),
    /// The build-output folders found so far, replacing any earlier list. More
    /// can appear, and their evidence and estimates can still change.
    BuildOutputs(BuildOutputs),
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
}

/// A running scan. Dropping it stops event delivery; call `cancel` to stop the
/// worker while retaining its final partial result.
pub struct ScanHandle {
    tool_managed_disks: Vec<ToolManagedDisk>,
    events: Receiver<ScanEvent>,
    control: ScanControl,
    /// Set while a candidate list waits to be read, so that lists cannot pile
    /// up behind a window that has stopped reading.
    list_waiting: Arc<AtomicBool>,
}

impl ScanHandle {
    /// Docker and WSL disks on the scanned drive, including outside the scan root.
    pub fn tool_managed_disks(&self) -> &[ToolManagedDisk] {
        &self.tool_managed_disks
    }

    pub fn cancel(&self) {
        self.control.cancel();
    }

    pub fn try_iter(&self) -> impl Iterator<Item = ScanEvent> {
        self.events
            .try_iter()
            .inspect(|event| self.note_read(event))
    }

    pub fn iter(&self) -> impl Iterator<Item = ScanEvent> {
        self.events.iter().inspect(|event| self.note_read(event))
    }

    fn note_read(&self, event: &ScanEvent) {
        if matches!(event, ScanEvent::BuildOutputs(_)) {
            self.list_waiting.store(false, Ordering::Release);
        }
    }
}

impl Drop for ScanHandle {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

pub(crate) fn start(
    root: PathBuf,
    control: ScanControl,
    protected_locations: ProtectedLocations,
    user_profile: Option<PathBuf>,
    environment: Arc<dyn Environment>,
    tool_managed_disks: Vec<ToolManagedDisk>,
) -> ScanHandle {
    let (events, receiver) = mpsc::channel();
    let worker_control = control.clone();
    let list_waiting = Arc::new(AtomicBool::new(false));
    let worker_list_waiting = Arc::clone(&list_waiting);
    let worker_disks = tool_managed_disks.clone();
    thread::spawn(move || {
        let sync_roots = environment.sync_roots();
        let walker = SystemWalker::new(environment.clone(), sync_roots.clone().unwrap_or_default());
        let result = walk(
            root,
            &worker_control,
            &walker,
            &events,
            &worker_list_waiting,
            protected_locations,
            user_profile,
            worker_disks,
            sync_roots,
        );
        let _ = events.send(ScanEvent::Finished(result));
    });
    ScanHandle {
        tool_managed_disks,
        events: receiver,
        control,
        list_waiting,
    }
}

fn walk(
    root: PathBuf,
    control: &ScanControl,
    filesystem: &impl Walker,
    events: &Sender<ScanEvent>,
    list_waiting: &AtomicBool,
    protected_locations: ProtectedLocations,
    user_profile: Option<PathBuf>,
    tool_managed_disks: Vec<ToolManagedDisk>,
    sync_roots: Option<Vec<PathBuf>>,
) -> ScanResult {
    let mut progress = ScanProgress::default();
    let mut skipped_paths = Vec::new();
    let mut last_progress = None;
    let mut last_list = None;
    let mut seen_files = HashSet::new();
    let mut build_outputs = BuildOutputDiscovery::new(&root, protected_locations, user_profile)
        .with_tool_managed_disks(tool_managed_disks.clone());
    build_outputs.set_sync_roots(sync_roots);

    send_progress(&progress, events, &mut last_progress);
    let cancelled = filesystem.walk(&root, &control.cancelled, &mut |entry| {
        match entry {
            WalkerItem::Folder { path, is_root } => {
                build_outputs.visit_folder(path);
                progress.visited += 1;
                progress.processed += 1;
                if !is_root {
                    progress.totals.folders += 1;
                }
            }
            WalkerItem::File {
                path,
                logical_size,
                allocated_size,
                file_id,
                hard_link_count,
            } => {
                build_outputs.visit_file(
                    path,
                    logical_size,
                    allocated_size,
                    file_id,
                    hard_link_count,
                );
                progress.visited += 1;
                progress.processed += 1;
                progress.totals.files += 1;
                let is_new_file = file_id.is_none_or(|id| seen_files.insert(id));
                if is_new_file {
                    progress.totals.unique_files += 1;
                    progress.totals.logical_bytes =
                        progress.totals.logical_bytes.saturating_add(logical_size);
                    let estimated_size = allocated_size.unwrap_or_else(|| {
                        progress.totals.approximate_size = true;
                        logical_size
                    });
                    progress.totals.bytes = progress.totals.bytes.saturating_add(estimated_size);
                    progress.totals.logical_size_differs |=
                        allocated_size.is_some_and(|allocated| allocated != logical_size);
                } else {
                    progress.totals.hard_link_aliases += 1;
                }
            }
            WalkerItem::CloudOnly { path } => {
                progress.visited += 1;
                build_outputs.visit_cloud_only(&path);
                record_skip(
                    &mut progress,
                    &mut skipped_paths,
                    path,
                    SkipReason::CloudOnly,
                );
            }
            WalkerItem::Link { path } => {
                progress.visited += 1;
                record_skip(&mut progress, &mut skipped_paths, path, SkipReason::Link);
            }
            WalkerItem::Error { path, error } => {
                progress.visited += 1;
                record_io_skip(&mut progress, &mut skipped_paths, path, error);
            }
        }
        send_progress(&progress, events, &mut last_progress);
        send_build_outputs(&mut build_outputs, events, list_waiting, &mut last_list);
    });

    if cancelled {
        record_skip(
            &mut progress,
            &mut skipped_paths,
            root.clone(),
            SkipReason::Cancelled,
        );
    }

    let unread_paths: Vec<_> = skipped_paths
        .iter()
        .filter(|skip| !matches!(skip.reason, SkipReason::Link))
        .map(|skip| skip.path.clone())
        .collect();
    let build_outputs = build_outputs.finish(cancelled, &unread_paths);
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
        build_outputs,
        tool_managed_disks,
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

/// Sends the candidates found so far, if they have changed, the last list has
/// been read and enough time has passed.
fn send_build_outputs(
    build_outputs: &mut BuildOutputDiscovery,
    events: &Sender<ScanEvent>,
    list_waiting: &AtomicBool,
    last_list: &mut Option<Instant>,
) {
    if list_waiting.load(Ordering::Acquire)
        || last_list.is_some_and(|sent| sent.elapsed() < LIST_INTERVAL)
    {
        return;
    }
    if let Some(found) = build_outputs.list_if_changed() {
        list_waiting.store(true, Ordering::Release);
        if events.send(ScanEvent::BuildOutputs(found)).is_ok() {
            *last_list = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RecoveryEstimate, Review, TickState};

    struct MissingAllocationWalker;

    struct InterruptedBuildWalker {
        cancelled: bool,
    }

    impl Walker for InterruptedBuildWalker {
        fn walk(
            &self,
            root: &std::path::Path,
            _cancelled: &AtomicBool,
            visit: &mut dyn FnMut(WalkerItem),
        ) -> bool {
            for project in ["readable", "interrupted"] {
                visit(WalkerItem::File {
                    path: root.join(project).join("Cargo.toml"),
                    logical_size: 1,
                    allocated_size: Some(1),
                    file_id: None,
                    hard_link_count: None,
                });
                visit(WalkerItem::File {
                    path: root.join(project).join("target/output"),
                    logical_size: 10,
                    allocated_size: Some(10),
                    file_id: None,
                    hard_link_count: None,
                });
            }
            if !self.cancelled {
                visit(WalkerItem::Error {
                    path: root.join("interrupted/target/private"),
                    error: io::Error::from(io::ErrorKind::PermissionDenied),
                });
            }
            self.cancelled
        }
    }

    #[test]
    fn interrupted_folders_are_never_preselected() {
        for cancelled in [false, true] {
            let root = PathBuf::from("fixture");
            let (sender, _receiver) = mpsc::channel();
            let result = walk(
                root.clone(),
                &ScanControl::new(),
                &InterruptedBuildWalker { cancelled },
                &sender,
                &AtomicBool::new(false),
                ProtectedLocations::default(),
                Some(PathBuf::from("profile")),
                Vec::new(),
                Some(Vec::new()),
            );
            let mut review = Review::default();
            review.update(result.build_outputs);
            assert_eq!(
                review.tick_state(&root.join("interrupted/target")),
                TickState::Unticked
            );
            assert_eq!(
                review.tick_state(&root.join("readable/target")),
                if cancelled {
                    TickState::Unticked
                } else {
                    TickState::Ticked
                }
            );
        }
    }

    impl Walker for MissingAllocationWalker {
        fn walk(
            &self,
            _root: &std::path::Path,
            _cancelled: &AtomicBool,
            visit: &mut dyn FnMut(WalkerItem),
        ) -> bool {
            visit(WalkerItem::Folder {
                path: PathBuf::from("fixture"),
                is_root: true,
            });
            visit(WalkerItem::File {
                path: PathBuf::from("fixture/file"),
                logical_size: 73,
                allocated_size: None,
                file_id: None,
                hard_link_count: None,
            });
            false
        }
    }

    /// Reports a nested folder and the build folder around it before the
    /// project file beside that build folder. The Windows walker can do this,
    /// because it reports entries as directory reads finish.
    struct LateProjectFileWalker;

    impl Walker for LateProjectFileWalker {
        fn walk(
            &self,
            root: &std::path::Path,
            _cancelled: &AtomicBool,
            visit: &mut dyn FnMut(WalkerItem),
        ) -> bool {
            visit(WalkerItem::Folder {
                path: root.join("target/app/node_modules"),
                is_root: false,
            });
            visit(WalkerItem::Folder {
                path: root.join("target"),
                is_root: false,
            });
            visit(WalkerItem::File {
                path: root.join("Cargo.toml"),
                logical_size: 1,
                allocated_size: Some(1),
                file_id: None,
                hard_link_count: None,
            });
            false
        }
    }

    #[test]
    fn a_tick_is_dropped_when_its_folder_stops_being_a_candidate() {
        let root = PathBuf::from("fixture");
        let nested = root.join("target/app/node_modules");
        let (sender, receiver) = mpsc::channel();
        let result = walk(
            root,
            &ScanControl::new(),
            &LateProjectFileWalker,
            &sender,
            &AtomicBool::new(false),
            ProtectedLocations::default(),
            None,
            Vec::new(),
            Some(Vec::new()),
        );
        let found_so_far = receiver
            .try_iter()
            .find_map(|event| match event {
                ScanEvent::BuildOutputs(found) => Some(found),
                _ => None,
            })
            .expect("a list should arrive during the walk");
        let mut review = Review::default();
        review.update(found_so_far);
        review.set_ticked(&nested, true);
        assert_eq!(review.tick_state(&nested), TickState::Pending);

        review.update(result.build_outputs);

        assert_eq!(review.tick_state(&nested), TickState::Unticked);
        assert_eq!(review.selected_recovery(), RecoveryEstimate::default());
    }

    #[test]
    fn logical_size_is_used_and_marked_approximate_when_allocation_is_missing() {
        let (sender, _receiver) = mpsc::channel();
        let result = walk(
            PathBuf::from("fixture"),
            &ScanControl::new(),
            &MissingAllocationWalker,
            &sender,
            &AtomicBool::new(false),
            ProtectedLocations::default(),
            None,
            Vec::new(),
            Some(Vec::new()),
        );
        assert_eq!(result.progress.totals.bytes, 73);
        assert_eq!(result.progress.totals.logical_bytes, 73);
        assert!(result.progress.totals.approximate_size);
        assert_eq!(result.status, ScanStatus::Complete);
    }
}
