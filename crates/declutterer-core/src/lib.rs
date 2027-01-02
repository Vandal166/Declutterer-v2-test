//! UI-independent core of the disk cleanup tool.

use std::path::Path;

mod build_output;
mod cleanup;
mod elevation;
mod environment;
mod recycle_bin;
mod removal;
mod review;
mod root;
mod scan;
mod tool_managed;
mod walker;

pub use build_output::{
    BuildOutputCandidate, BuildOutputClass, BuildOutputEvidence, BuildOutputPreselection,
    BuildOutputSelectionBlock, BuildOutputs, RecoveryEstimate,
};
pub use cleanup::{
    ApprovedCleanup, CleanupEvent, CleanupHandle, CleanupItem, CleanupMode, CleanupOutcome,
    CleanupReport, CleanupSkip, CleanupSummary, FinalConfirmation, FirstConfirmation, ItemOutcome,
    Leftover,
};
pub use elevation::{
    ElevationAvailability, administrator_elevation_availability, administrator_rescan_root,
    request_administrator_rescan,
};
pub use environment::{
    DriveInfo, DriveSpace, Environment, ProtectedLocations, RecycleBinStatus, SystemEnvironment,
    VolumeKind,
};
pub use review::{Review, TickState};
pub use root::{FolderListing, Refusal, ScanPlan, display_path};
pub use scan::{
    ScanControl, ScanEvent, ScanHandle, ScanPhase, ScanProgress, ScanResult, ScanStatus,
    SkipReason, SkippedPath, Totals,
};
pub use tool_managed::{ToolManagedDisk, ToolManagedDiskKind};

pub struct Session<E: Environment> {
    environment: std::sync::Arc<E>,
}

impl<E: Environment> Session<E> {
    pub fn new(environment: E) -> Self {
        Self {
            environment: std::sync::Arc::new(environment),
        }
    }

    /// Fixed and removable drives with their current capacity information.
    pub fn drives(&self) -> Vec<DriveInfo> {
        let mut drives: Vec<_> = self
            .environment
            .drive_roots()
            .into_iter()
            .filter_map(|root| {
                let kind = self.environment.volume_kind(&root);
                matches!(kind, VolumeKind::Fixed | VolumeKind::Removable).then(|| DriveInfo {
                    space: self.environment.drive_space(&root),
                    root,
                    kind,
                })
            })
            .collect();
        drives.sort_by(|left, right| left.root.cmp(&right.root));
        drives
    }

    pub fn prepare(&self, typed: &str) -> Result<ScanPlan, Refusal> {
        root::check(typed, self.environment.as_ref())
    }

    /// Checks an exact filesystem path selected by the in-app browser.
    pub fn prepare_path(&self, path: &Path) -> Result<ScanPlan, Refusal> {
        root::check_path(path, self.environment.as_ref())
    }

    pub fn browse(&self, typed: &str) -> Result<FolderListing, Refusal> {
        root::browse(typed, self.environment.as_ref())
    }

    /// Lists child folders for an exact path selected by the in-app browser.
    pub fn browse_path(&self, path: &Path) -> Result<FolderListing, Refusal> {
        root::browse_path(path, self.environment.as_ref())
    }

    /// Actual capacity and free space, read now, of the drive holding the
    /// planned scan. Selection estimates are never added to it.
    pub fn volume_space(&self, plan: &ScanPlan) -> Option<DriveSpace> {
        self.environment.drive_space(&plan.root)
    }

    /// Whether recycling can be offered for the scanned volume.
    pub fn recycle_bin_status(&self, plan: &ScanPlan) -> RecycleBinStatus {
        self.environment.recycle_bin_status(&plan.root)
    }

    pub fn start(&self, plan: &ScanPlan) -> ScanHandle {
        self.start_with_control(plan, ScanControl::new())
    }

    /// Starts a scan with a caller-owned cancellation signal. The same control
    /// can be used to cancel before the worker starts or while it is running.
    pub fn start_with_control(&self, plan: &ScanPlan, control: ScanControl) -> ScanHandle {
        scan::start(
            plan.root.clone(),
            control,
            self.environment.protected_locations(),
            self.environment.user_profile(),
            self.environment.clone(),
            self.environment.tool_managed_disks(&plan.root),
        )
    }

    /// The first confirmation for removing what is ticked, in the mode the user
    /// chose, or `None` if nothing is ticked. It takes the scan's result, so it
    /// is only possible once a scan has completed or been cancelled. Nothing is
    /// removed until the chosen mode is confirmed and `clean_up` is called.
    pub fn request_cleanup(
        &self,
        plan: &ScanPlan,
        result: &ScanResult,
        review: &Review,
        mode: CleanupMode,
    ) -> Option<FirstConfirmation> {
        let items = review.cleanup_items();
        if mode == CleanupMode::MoveToRecycleBin
            && !matches!(self.recycle_bin_status(plan), RecycleBinStatus::Available)
        {
            return None;
        }
        (!items.is_empty()).then(|| {
            FirstConfirmation::new(
                &plan.root,
                CleanupSummary {
                    mode,
                    items,
                    estimate: review.selected_recovery(),
                    partial_results: matches!(result.status, ScanStatus::Partial { .. }),
                    synced_items: review.selected_synced_items(),
                },
            )
        })
    }

    /// Re-checks and removes the approved items on a worker thread.
    pub fn clean_up(&self, approved: ApprovedCleanup) -> CleanupHandle {
        cleanup::start(self.environment.clone(), approved)
    }
}
