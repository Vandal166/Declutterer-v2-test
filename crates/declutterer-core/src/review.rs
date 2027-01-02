//! What the user has ticked among the candidates a scan has found.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use crate::{
    build_output::{BuildOutputPreselection, BuildOutputs, RecoveryEstimate, path_is_within},
    cleanup::CleanupItem,
};

/// Whether a candidate is part of the selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TickState {
    Unticked,
    Ticked,
    /// The user requested this folder, but its contents are still being read.
    /// Pending folders are excluded from the actual selection and recovery.
    Pending,
    /// Included by a ticked ancestor. It can be unticked to preserve its subtree.
    IncludedByParent,
}

/// The candidates found by one scan and the ones the user has ticked.
#[derive(Debug, Default)]
pub struct Review {
    found: BuildOutputs,
    ticked: HashSet<PathBuf>,
    excluded: HashSet<PathBuf>,
    /// Rows the user explicitly preserved, even if later evidence hides them.
    preserved_rows: HashSet<PathBuf>,
    /// Paths explicitly touched by the user, including unticked rows.
    touched: HashSet<PathBuf>,
    automatic: HashSet<PathBuf>,
}

impl Review {
    /// Takes the latest candidate list from the scan. Ticks on folders that are
    /// no longer candidates are dropped, so nothing unseen stays selected.
    pub fn update(&mut self, found: BuildOutputs) {
        let found = found.with_preserved(&self.preserved_rows);
        self.ticked.retain(|path| {
            found
                .position(path)
                .is_some_and(|index| found[index].selection_block.is_none())
        });
        self.excluded.retain(|path| found.position(path).is_some());
        self.preserved_rows
            .retain(|path| found.position(path).is_some());
        self.automatic.retain(|path| {
            let eligible = found.position(path).is_some_and(|index| {
                found[index].preselection == BuildOutputPreselection::Eligible
                    && found[index].selection_block.is_none()
            });
            if !eligible {
                self.ticked.remove(path);
            }
            eligible
        });
        self.found = found;
        self.preselect();
    }

    fn preselect(&mut self) {
        // Prefer an eligible outer folder over separately ticking its children.
        let mut eligible: Vec<_> = self
            .found
            .iter()
            .filter(|candidate| {
                candidate.preselection == BuildOutputPreselection::Eligible
                    && candidate.selection_block.is_none()
            })
            .map(|candidate| candidate.path.clone())
            .collect();
        eligible.sort_by_key(|path| path.components().count());
        for path in eligible {
            if self
                .touched
                .iter()
                .any(|touched| touched.starts_with(&path) || path.starts_with(touched))
                || self.tick_state(&path) != TickState::Unticked
            {
                continue;
            }
            self.ticked.insert(path.clone());
            self.automatic.insert(path);
        }
    }

    pub fn candidates(&self) -> &BuildOutputs {
        &self.found
    }

    /// Ticks or unticks a listed candidate, including one selected by a parent.
    pub fn set_ticked(&mut self, path: &Path, ticked: bool) {
        let Some(position) = self.found.position(path) else {
            return;
        };
        if self.found[position].selection_block.is_some() {
            return;
        }
        self.touched.insert(path.to_path_buf());
        self.automatic.remove(path);
        let inherited = self.selected_ancestor(position);
        if ticked {
            if self.tick_state(path) != TickState::Unticked {
                return;
            }
            self.excluded.retain(|other| !other.starts_with(path));
            if !inherited {
                self.ticked.insert(path.to_path_buf());
            }
        } else {
            self.ticked.remove(path);
            if inherited {
                // Preserving a subtree also removes any explicit selections inside it.
                self.ticked.retain(|other| !other.starts_with(path));
                self.excluded.retain(|other| !other.starts_with(path));
                self.excluded.insert(path.to_path_buf());
                self.preserved_rows.insert(path.to_path_buf());
            } else {
                self.excluded.remove(path);
            }
        }
    }

    pub fn tick_state(&self, path: &Path) -> TickState {
        let Some(position) = self.found.position(path) else {
            return TickState::Unticked;
        };
        if self.found[position].selection_block.is_some() || self.excluded.contains(path) {
            TickState::Unticked
        } else if !self.found[position].contents_complete
            && (self.selected_ancestor(position) || self.ticked.contains(path))
        {
            TickState::Pending
        } else if self.selected_ancestor(position) {
            TickState::IncludedByParent
        } else if self.ticked.contains(path) {
            TickState::Ticked
        } else {
            TickState::Unticked
        }
    }

    fn selected_ancestor(&self, position: usize) -> bool {
        for outer in self.found.containing(position) {
            let path = &self.found[outer].path;
            if self.excluded.contains(path) {
                return false;
            }
            if self.ticked.contains(path) {
                return true;
            }
        }
        false
    }

    /// Each ticked folder, in list order, with the folders inside it that the
    /// user unticked to keep.
    pub(crate) fn cleanup_items(&self) -> Vec<CleanupItem> {
        self.found
            .iter()
            .filter(|candidate| self.tick_state(&candidate.path) == TickState::Ticked)
            .map(|candidate| {
                let mut preserved: Vec<_> = self
                    .excluded
                    .iter()
                    .filter(|path| path_is_within(path, &candidate.path))
                    .cloned()
                    .collect();
                preserved.sort();
                CleanupItem {
                    candidate: candidate.clone(),
                    preserved,
                }
            })
            .collect()
    }

    /// Selected folders that reach a sync root. Deleting these also deletes
    /// their contents from the cloud and other synced devices.
    pub fn selected_synced_items(&self) -> Vec<PathBuf> {
        let mut paths: Vec<_> = self
            .found
            .iter()
            .filter(|candidate| {
                candidate.is_synced && self.tick_state(&candidate.path) == TickState::Ticked
            })
            .map(|candidate| candidate.path.clone())
            .collect();
        paths.sort();
        paths
    }

    /// What removing the selection would free. Bytes under both a parent and a
    /// child count once, as does a file with several names. A hard-linked file
    /// counts only when all its names are selected.
    pub fn selected_recovery(&self) -> RecoveryEstimate {
        let selected: Vec<bool> = self
            .found
            .iter()
            .map(|candidate| {
                matches!(
                    self.tick_state(&candidate.path),
                    TickState::Ticked | TickState::IncludedByParent
                )
            })
            .collect();
        self.found.recovery(&selected)
    }
}
