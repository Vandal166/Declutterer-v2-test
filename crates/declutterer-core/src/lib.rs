//! UI-independent core of the disk cleanup tool.

mod environment;
mod root;
mod scan;

use std::sync::mpsc::Receiver;

pub use environment::{Environment, SystemEnvironment, VolumeKind};
pub use root::{Refusal, ScanPlan};
pub use scan::{ScanEvent, Totals};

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

    pub fn start(&self, plan: &ScanPlan) -> Receiver<ScanEvent> {
        scan::start(plan.root.clone())
    }
}
