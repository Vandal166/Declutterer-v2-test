use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use crate::environment::ProtectedLocations;

/// A recognized generated-project folder name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildOutputClass {
    Target,
    Bin,
    Obj,
    NodeModules,
    VirtualEnv,
}

impl BuildOutputClass {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Target => "target",
            Self::Bin => "bin",
            Self::Obj => "obj",
            Self::NodeModules => "node_modules",
            Self::VirtualEnv => ".venv",
        }
    }
}

/// Concrete evidence used to surface a build-output folder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BuildOutputEvidence {
    /// A recognized project file sits beside the candidate folder.
    ProjectFile(PathBuf),
    /// The folder name matched, but no matching project file was found beside it.
    NameOnly,
}

/// A build-output directory found during a scan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildOutputCandidate {
    pub path: PathBuf,
    pub class: BuildOutputClass,
    /// Allocated bytes that should be recoverable when this folder is removed.
    pub estimated_recoverable_bytes: u64,
    /// Logical bytes for files included in the recovery estimate.
    pub logical_bytes: u64,
    /// True if the estimate used logical size because allocated size was unavailable.
    pub approximate_size: bool,
    /// True if any included file has a logical size different from its allocated size.
    pub logical_size_differs: bool,
    pub evidence: BuildOutputEvidence,
    /// Nearest containing build-output candidate, when this is nested.
    pub parent: Option<PathBuf>,
}

#[derive(Default)]
struct CandidateEstimate {
    recoverable_bytes: u64,
    logical_bytes: u64,
    approximate_size: bool,
    logical_size_differs: bool,
}

impl CandidateEstimate {
    fn add_file(&mut self, logical_size: u64, allocated_size: Option<u64>) {
        match allocated_size {
            Some(allocated) => {
                self.recoverable_bytes = self.recoverable_bytes.saturating_add(allocated);
                self.logical_size_differs |= allocated != logical_size;
            }
            None => {
                self.recoverable_bytes = self.recoverable_bytes.saturating_add(logical_size);
                self.approximate_size = true;
            }
        }
        self.logical_bytes = self.logical_bytes.saturating_add(logical_size);
    }
}

struct PendingCandidate {
    path: PathBuf,
    class: BuildOutputClass,
    evidence: BuildOutputEvidence,
    parent: Option<PathBuf>,
    estimate: CandidateEstimate,
}

struct HardLinkedFile {
    logical_size: u64,
    allocated_size: Option<u64>,
    hard_link_count: u64,
    aliases_by_candidate: HashMap<PathBuf, u64>,
}

#[derive(Default)]
struct ProjectFiles {
    cargo: Option<PathBuf>,
    dotnet: Option<PathBuf>,
    node: Option<PathBuf>,
    python: Option<PathBuf>,
}

impl ProjectFiles {
    fn record(&mut self, path: PathBuf) {
        if matches_project_file(BuildOutputClass::Target, &path) {
            keep_smallest(&mut self.cargo, &path);
        }
        if matches_project_file(BuildOutputClass::Bin, &path) {
            keep_smallest(&mut self.dotnet, &path);
        }
        if matches_project_file(BuildOutputClass::NodeModules, &path) {
            keep_smallest(&mut self.node, &path);
        }
        if matches_project_file(BuildOutputClass::VirtualEnv, &path) {
            keep_smallest(&mut self.python, &path);
        }
    }

    fn matching(&self, class: BuildOutputClass) -> Option<&PathBuf> {
        match class {
            BuildOutputClass::Target => self.cargo.as_ref(),
            BuildOutputClass::Bin | BuildOutputClass::Obj => self.dotnet.as_ref(),
            BuildOutputClass::NodeModules => self.node.as_ref(),
            BuildOutputClass::VirtualEnv => self.python.as_ref(),
        }
    }
}

fn keep_smallest(slot: &mut Option<PathBuf>, path: &Path) {
    if slot.as_ref().is_none_or(|current| path < current.as_path()) {
        *slot = Some(path.to_path_buf());
    }
}

/// Incrementally discovers candidates and aggregates their estimates while the
/// walker visits entries. It retains candidate paths and project markers, not
/// a path and metadata record for every scanned file.
pub(crate) struct BuildOutputDiscovery {
    root: PathBuf,
    protected_locations: ProtectedLocations,
    possible: HashMap<PathBuf, BuildOutputClass>,
    estimates: HashMap<PathBuf, CandidateEstimate>,
    project_files: HashMap<PathBuf, ProjectFiles>,
    hard_linked_files: HashMap<(u64, u64), HardLinkedFile>,
}

impl BuildOutputDiscovery {
    pub(crate) fn new(root: &Path, protected_locations: ProtectedLocations) -> Self {
        Self {
            root: root.to_path_buf(),
            protected_locations,
            possible: HashMap::new(),
            estimates: HashMap::new(),
            project_files: HashMap::new(),
            hard_linked_files: HashMap::new(),
        }
    }

    pub(crate) fn visit_folder(&mut self, path: PathBuf) {
        if let Some(class) = class_for_path(&path) {
            self.possible.insert(path, class);
        }
    }

    pub(crate) fn visit_file(
        &mut self,
        path: PathBuf,
        logical_size: u64,
        allocated_size: Option<u64>,
        file_id: Option<(u64, u64)>,
        hard_link_count: Option<u64>,
    ) {
        if is_project_file(&path) {
            if let Some(parent) = path.parent() {
                self.project_files
                    .entry(parent.to_path_buf())
                    .or_default()
                    .record(path.clone());
            }
        }

        let candidate_ancestors = self.candidate_ancestors(&path);
        match (file_id, hard_link_count) {
            (Some(_), None) => {}
            (Some(file_id), Some(link_count)) if link_count > 1 => {
                let file =
                    self.hard_linked_files
                        .entry(file_id)
                        .or_insert_with(|| HardLinkedFile {
                            logical_size,
                            allocated_size,
                            hard_link_count: link_count,
                            aliases_by_candidate: HashMap::new(),
                        });
                file.hard_link_count = file.hard_link_count.max(link_count);
                for candidate in candidate_ancestors {
                    *file.aliases_by_candidate.entry(candidate).or_default() += 1;
                }
            }
            (file_id, link_count) => {
                if file_id.is_none() && link_count.is_some_and(|count| count > 1) {
                    return;
                }
                for candidate in candidate_ancestors {
                    if self.can_surface(&candidate) {
                        self.estimates
                            .entry(candidate)
                            .or_default()
                            .add_file(logical_size, allocated_size);
                    }
                }
            }
        }
    }

    pub(crate) fn finish(mut self) -> Vec<BuildOutputCandidate> {
        for file in std::mem::take(&mut self.hard_linked_files).into_values() {
            for (candidate, aliases) in file.aliases_by_candidate {
                if aliases == file.hard_link_count {
                    self.estimates
                        .entry(candidate)
                        .or_default()
                        .add_file(file.logical_size, file.allocated_size);
                }
            }
        }

        let mut possible: Vec<_> = std::mem::take(&mut self.possible).into_iter().collect();
        possible.sort_by(|(left, _), (right, _)| {
            left.components()
                .count()
                .cmp(&right.components().count())
                .then_with(|| left.cmp(right))
        });

        let mut candidates: Vec<PendingCandidate> = Vec::new();
        let mut candidate_indices = HashMap::new();
        for (path, class) in possible {
            if !self.can_surface(&path) {
                continue;
            }

            let mut parent = None;
            let mut hidden_by_project_candidate = false;
            let mut ancestor = path.parent();
            while let Some(ancestor_path) = ancestor {
                if let Some(index) = candidate_indices.get(ancestor_path) {
                    let candidate: &PendingCandidate = &candidates[*index];
                    if matches!(&candidate.evidence, BuildOutputEvidence::ProjectFile(_)) {
                        hidden_by_project_candidate = true;
                        break;
                    }
                    if parent.is_none() {
                        parent = Some(candidate.path.clone());
                    }
                }
                if ancestor_path == self.root {
                    break;
                }
                ancestor = ancestor_path.parent();
            }
            if hidden_by_project_candidate {
                continue;
            }

            let evidence = path
                .parent()
                .and_then(|parent| self.project_files.get(parent))
                .and_then(|files| files.matching(class))
                .cloned()
                .or_else(|| {
                    (path == self.root)
                        .then(|| {
                            path.parent()
                                .and_then(|parent| matching_project_file_in_parent(parent, class))
                        })
                        .flatten()
                })
                .map(BuildOutputEvidence::ProjectFile)
                .unwrap_or(BuildOutputEvidence::NameOnly);

            let index = candidates.len();
            candidate_indices.insert(path.clone(), index);
            candidates.push(PendingCandidate {
                estimate: self.estimates.remove(&path).unwrap_or_default(),
                path,
                class,
                evidence,
                parent,
            });
        }

        let mut candidates: Vec<_> = candidates
            .into_iter()
            .map(|candidate| BuildOutputCandidate {
                path: candidate.path,
                class: candidate.class,
                estimated_recoverable_bytes: candidate.estimate.recoverable_bytes,
                logical_bytes: candidate.estimate.logical_bytes,
                approximate_size: candidate.estimate.approximate_size,
                logical_size_differs: candidate.estimate.logical_size_differs,
                evidence: candidate.evidence,
                parent: candidate.parent,
            })
            .collect();
        candidates.sort_by(|left, right| {
            right
                .estimated_recoverable_bytes
                .cmp(&left.estimated_recoverable_bytes)
                .then_with(|| left.path.cmp(&right.path))
        });
        candidates
    }

    fn can_surface(&self, candidate: &Path) -> bool {
        if self
            .protected_locations
            .locked_roots
            .iter()
            .any(|protected| candidate.starts_with(protected))
        {
            return false;
        }
        self.protected_locations.roots.iter().all(|protected| {
            !candidate.starts_with(protected) || self.root.as_path() == protected.as_path()
        })
    }

    fn candidate_ancestors(&self, path: &Path) -> Vec<PathBuf> {
        let mut ancestors = Vec::new();
        let mut folder = path.parent();
        while let Some(path) = folder {
            if class_for_path(path).is_some() && self.can_surface(path) {
                ancestors.push(path.to_path_buf());
            }
            if path == self.root {
                break;
            }
            folder = path.parent();
        }
        ancestors
    }
}

fn is_project_file(path: &Path) -> bool {
    [
        BuildOutputClass::Target,
        BuildOutputClass::Bin,
        BuildOutputClass::NodeModules,
        BuildOutputClass::VirtualEnv,
    ]
    .into_iter()
    .any(|class| matches_project_file(class, path))
}

fn class_for_path(path: &Path) -> Option<BuildOutputClass> {
    let name = path.file_name()?.to_string_lossy();
    if name.eq_ignore_ascii_case("target") {
        Some(BuildOutputClass::Target)
    } else if name.eq_ignore_ascii_case("bin") {
        Some(BuildOutputClass::Bin)
    } else if name.eq_ignore_ascii_case("obj") {
        Some(BuildOutputClass::Obj)
    } else if name.eq_ignore_ascii_case("node_modules") {
        Some(BuildOutputClass::NodeModules)
    } else if name.eq_ignore_ascii_case(".venv") {
        Some(BuildOutputClass::VirtualEnv)
    } else {
        None
    }
}

fn matching_project_file_in_parent(parent: &Path, class: BuildOutputClass) -> Option<PathBuf> {
    fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            entry
                .file_type()
                .ok()
                .filter(|file_type| file_type.is_file())
                .map(|_| entry.path())
        })
        .filter(|path| matches_project_file(class, path))
        .min()
}

fn matches_project_file(class: BuildOutputClass, path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    match class {
        BuildOutputClass::Target => name.eq_ignore_ascii_case("Cargo.toml"),
        BuildOutputClass::Bin | BuildOutputClass::Obj => {
            extension.eq_ignore_ascii_case("csproj")
                || extension.eq_ignore_ascii_case("fsproj")
                || extension.eq_ignore_ascii_case("vbproj")
        }
        BuildOutputClass::NodeModules => name.eq_ignore_ascii_case("package.json"),
        BuildOutputClass::VirtualEnv => {
            name.eq_ignore_ascii_case("pyproject.toml")
                || name.eq_ignore_ascii_case("requirements.txt")
        }
    }
}
