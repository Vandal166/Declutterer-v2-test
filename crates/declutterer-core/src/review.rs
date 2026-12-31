//! What the user has ticked among the candidates a scan has found.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use crate::build_output::{BuildOutputs, RecoveryEstimate};

/// Whether a candidate is part of the selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TickState {
    Unticked,
    Ticked,
    /// Inside a ticked candidate, so it is selected and cannot be unticked.
    IncludedByParent,
}

/// The candidates found by one scan and the ones the user has ticked.
#[derive(Debug, Default)]
pub struct Review {
    found: BuildOutputs,
    ticked: HashSet<PathBuf>,
}

impl Review {
    /// Takes the latest candidate list from the scan. Ticks on folders that are
    /// no longer candidates are dropped, so nothing unseen stays selected.
    pub fn update(&mut self, found: BuildOutputs) {
        self.ticked.retain(|path| found.position(path).is_some());
        self.found = found;
    }

    pub fn candidates(&self) -> &BuildOutputs {
        &self.found
    }

    /// Ticks or unticks a listed candidate. A candidate included by a ticked
    /// parent cannot be changed.
    pub fn set_ticked(&mut self, path: &Path, ticked: bool) {
        if self.found.position(path).is_none()
            || self.tick_state(path) == TickState::IncludedByParent
        {
            return;
        }
        if ticked {
            self.ticked.insert(path.to_path_buf());
        } else {
            self.ticked.remove(path);
        }
    }

    pub fn tick_state(&self, path: &Path) -> TickState {
        let included = self.found.position(path).is_some_and(|position| {
            self.found
                .containing(position)
                .any(|outer| self.ticked.contains(&self.found[outer].path))
        });
        if included {
            TickState::IncludedByParent
        } else if self.ticked.contains(path) {
            TickState::Ticked
        } else {
            TickState::Unticked
        }
    }

    /// What removing the selection would free. Bytes under both a parent and a
    /// child count once, as does a file with several names. A hard-linked file
    /// counts only when all its names are selected.
    pub fn selected_recovery(&self) -> RecoveryEstimate {
        let selected: Vec<bool> = self
            .found
            .iter()
            .map(|candidate| self.tick_state(&candidate.path) != TickState::Unticked)
            .collect();
        self.found.recovery(&selected)
    }
}
