//! UI-independent core of the disk cleanup tool.

use std::path::Path;

mod build_output;
mod elevation;
mod environment;
mod review;
mod root;
mod scan;
mod tool_managed;
mod walker;

pub use build_output::{
    BuildOutputCandidate, BuildOutputClass, BuildOutputEvidence, BuildOutputPreselection,
    BuildOutputSelectionBlock, BuildOutputs, RecoveryEstimate,
};
pub use elevation::{
    ElevationAvailability, administrator_elevation_availability, administrator_rescan_root,
    request_administrator_rescan,
};
pub use environment::{
    DriveInfo, DriveSpace, Environment, ProtectedLocations, SystemEnvironment, VolumeKind,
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
}
