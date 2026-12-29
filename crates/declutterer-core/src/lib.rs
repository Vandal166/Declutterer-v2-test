//! UI-independent core of the disk cleanup tool.

mod environment;
mod root;
mod scan;
mod walker;

pub use environment::{Environment, SystemEnvironment, VolumeKind};
pub use root::{Refusal, ScanPlan};
pub use scan::{
    ScanControl, ScanEvent, ScanHandle, ScanPhase, ScanProgress, ScanResult, ScanStatus,
    SkipReason, SkippedPath, Totals,
};

pub struct Session<E: Environment> {
    environment: E,
}

impl<E: Environment> Session<E> {
    pub fn new(environment: E) -> Self {
        Self { environment }
    }

    pub fn prepare(&self, typed: &str) -> Result<ScanPlan, Refusal> {
        root::check(typed, &self.environment)
    }

    pub fn start(&self, plan: &ScanPlan) -> ScanHandle {
        self.start_with_control(plan, ScanControl::new())
    }

    /// Starts a scan with a caller-owned cancellation signal. The same control
    /// can be used to cancel before the worker starts or while it is running.
    pub fn start_with_control(&self, plan: &ScanPlan, control: ScanControl) -> ScanHandle {
        scan::start(plan.root.clone(), control)
    }
}
