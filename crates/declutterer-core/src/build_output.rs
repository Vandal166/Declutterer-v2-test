use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    ops::Deref,
    path::{Component, Path, PathBuf},
};

use crate::{environment::ProtectedLocations, tool_managed::ToolManagedDisk};

/// A recognized generated-project folder name.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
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

/// Why a build-output folder can or cannot start ticked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildOutputPreselection {
    Eligible,
    ScanRoot,
    NameOnly,
    ProfileLocation,
    UnknownProfile,
    ProtectedLocation,
    SyncedLocation,
    ContainsDatabase,
    ContainsToolManagedDisk,
    /// The scan has not finished reading the folder, or could not read it fully.
    Incomplete,
}

/// Why a candidate cannot be selected, even by the user.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BuildOutputSelectionBlock {
    CloudOnlyContents,
    SyncStatusUnavailable,
    IncompleteContents,
    ToolManagedDisk,
}

impl BuildOutputSelectionBlock {
    pub const fn reason(self) -> &'static str {
        match self {
            Self::CloudOnlyContents => "Folder contains cloud-only files or folders",
            Self::SyncStatusUnavailable => "Windows could not report registered sync roots",
            Self::IncompleteContents => "Folder could not be fully read",
            Self::ToolManagedDisk => "Folder contains a tool-managed disk",
        }
    }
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
    pub preselection: BuildOutputPreselection,
    /// This folder is inside or contains a registered sync root.
    pub is_synced: bool,
    /// A blocked candidate cannot be selected directly or through a parent.
    pub selection_block: Option<BuildOutputSelectionBlock>,
    /// True only after the scan has fully read this folder.
    pub contents_complete: bool,
    /// Nearest containing build-output candidate, when this is nested.
    pub parent: Option<PathBuf>,
    /// Database files the scan found anywhere inside this folder.
    pub databases: Vec<PathBuf>,
}

/// An estimate of the space that removing some files would free.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RecoveryEstimate {
    /// Allocated bytes, using logical size where allocated size was unavailable.
    pub estimated_recoverable_bytes: u64,
    /// Logical bytes of the files included in the estimate.
    pub logical_bytes: u64,
    /// True if the estimate used logical size because allocated size was unavailable.
    pub approximate_size: bool,
    /// True if any included file has a logical size different from its allocated size.
    pub logical_size_differs: bool,
}

impl RecoveryEstimate {
    fn of_file(logical_size: u64, allocated_size: Option<u64>) -> Self {
        Self {
            estimated_recoverable_bytes: allocated_size.unwrap_or(logical_size),
            logical_bytes: logical_size,
            approximate_size: allocated_size.is_none(),
            logical_size_differs: allocated_size.is_some_and(|allocated| allocated != logical_size),
        }
    }

    pub(crate) fn add(&mut self, other: Self) {
        self.estimated_recoverable_bytes = self
            .estimated_recoverable_bytes
            .saturating_add(other.estimated_recoverable_bytes);
        self.logical_bytes = self.logical_bytes.saturating_add(other.logical_bytes);
        self.approximate_size |= other.approximate_size;
        self.logical_size_differs |= other.logical_size_differs;
    }
}

/// The build-output folders found by a scan, with what is needed to estimate
/// what removing any set of them would free.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BuildOutputs {
    candidates: Vec<BuildOutputCandidate>,
    /// Position of each candidate in `candidates`.
    positions: HashMap<PathBuf, usize>,
    /// Position of each candidate's parent.
    parents: Vec<Option<usize>>,
    /// Single-named files directly owned by each candidate, excluding nested candidates.
    single_named: Vec<RecoveryEstimate>,
    /// Hard-linked files whose names are all inside candidates.
    hard_linked: Vec<HardLinkedSpace>,
    /// Full scan scopes, used to retain a previously excluded row if evidence
    /// later hides it inside a project folder.
    all_candidates: Option<Box<BuildOutputs>>,
}

/// Hard-linked files that have their names in the same candidates.
#[derive(Clone, Debug, Eq, PartialEq)]
struct HardLinkedSpace {
    /// For each name, the position of the innermost candidate holding it.
    names: Vec<usize>,
    estimate: RecoveryEstimate,
}

impl Deref for BuildOutputs {
    type Target = [BuildOutputCandidate];

    fn deref(&self) -> &Self::Target {
        &self.candidates
    }
}

impl BuildOutputs {
    /// Keep explicitly preserved rows available when later evidence hides them.
    pub(crate) fn with_preserved(mut self, preserved: &HashSet<PathBuf>) -> Self {
        let Some(all) = self.all_candidates.take() else {
            return self;
        };
        if !preserved.iter().any(|path| self.position(path).is_none()) {
            return self;
        }
        let visible: HashSet<_> = self.positions.keys().chain(preserved).collect();
        let mut positions = HashMap::new();
        let mut candidates = Vec::new();
        for candidate in &all.candidates {
            if visible.contains(&candidate.path) {
                positions.insert(candidate.path.clone(), candidates.len());
                candidates.push(candidate.clone());
            }
        }
        let retained = |position: usize| {
            std::iter::once(position)
                .chain(all.containing(position))
                .find_map(|index| positions.get(&all[index].path).copied())
        };
        let mut single_named = vec![RecoveryEstimate::default(); candidates.len()];
        for (index, estimate) in all.single_named.iter().enumerate() {
            if let Some(position) = retained(index) {
                single_named[position].add(*estimate);
            }
        }
        let paths: Vec<_> = candidates
            .iter()
            .map(|candidate| candidate.path.clone())
            .collect();
        let parents = candidates
            .iter_mut()
            .map(|candidate| {
                let original = all.position(&candidate.path).unwrap();
                let parent = all
                    .containing(original)
                    .find_map(|index| positions.get(&all[index].path).copied());
                candidate.parent = parent.map(|index| paths[index].clone());
                parent
            })
            .collect();
        let hard_linked = all
            .hard_linked
            .iter()
            .filter_map(|space| {
                let names: Option<Vec<_>> =
                    space.names.iter().map(|&index| retained(index)).collect();
                Some(HardLinkedSpace {
                    names: names?,
                    estimate: space.estimate,
                })
            })
            .collect();
        Self {
            candidates,
            positions,
            parents,
            single_named,
            hard_linked,
            all_candidates: None,
        }
    }

    /// How many candidates there are of each class, nested ones included.
    pub fn counts_by_class(&self) -> BTreeMap<BuildOutputClass, usize> {
        let mut counts = BTreeMap::new();
        for candidate in &self.candidates {
            *counts.entry(candidate.class).or_default() += 1;
        }
        counts
    }

    pub(crate) fn position(&self, path: &Path) -> Option<usize> {
        self.positions.get(path).copied()
    }

    /// Positions of the candidates containing the one at `position`, nearest first.
    pub(crate) fn containing(&self, position: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(self.parents[position], |&parent| self.parents[parent])
    }

    /// What removing the marked candidates would free. Each entry describes the
    /// selection of that candidate's own contents, including any nested overrides.
    pub(crate) fn recovery(&self, removed: &[bool]) -> RecoveryEstimate {
        let mut total = RecoveryEstimate::default();
        for (position, estimate) in self.single_named.iter().enumerate() {
            if removed[position] {
                total.add(*estimate);
            }
        }
        for space in &self.hard_linked {
            if space.names.iter().all(|&position| removed[position]) {
                total.add(space.estimate);
            }
        }
        total
    }
}

/// A folder with a build-output name, outside protected locations.
struct FoundFolder {
    path: PathBuf,
    class: BuildOutputClass,
    /// Files with a single name directly inside this candidate's scope.
    single_named: RecoveryEstimate,
    databases: Vec<PathBuf>,
    contains_cloud_only: bool,
}

struct HardLinkedFile {
    estimate: RecoveryEstimate,
    hard_link_count: u64,
    /// For each name inside a found folder, the innermost one holding it.
    names: Vec<usize>,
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
    user_profile: Option<PathBuf>,
    tool_managed_disks: Vec<ToolManagedDisk>,
    sync_roots: Option<Vec<PathBuf>>,
    /// None while walking or after cancellation, otherwise the paths not read.
    unread_paths: Option<Vec<PathBuf>>,
    finished: bool,
    /// The project file beside the scan root, which the walk never visits.
    root_project_file: Option<PathBuf>,
    folders: Vec<FoundFolder>,
    folder_indices: HashMap<PathBuf, usize>,
    project_files: HashMap<PathBuf, ProjectFiles>,
    hard_linked_files: HashMap<(u64, u64), HardLinkedFile>,
    /// Whether the candidates have changed since they were last listed.
    changed: bool,
}

/// The order of a candidate list.
#[derive(Clone, Copy)]
enum RowOrder {
    /// The order the walk found them in, so that rows stay put while it runs.
    AsFound,
    LargestFirst,
}

impl BuildOutputDiscovery {
    pub(crate) fn new(
        root: &Path,
        protected_locations: ProtectedLocations,
        user_profile: Option<PathBuf>,
    ) -> Self {
        let root_project_file = class_for_path(root)
            .zip(root.parent())
            .and_then(|(class, parent)| matching_project_file_in_parent(parent, class));
        Self {
            root: root.to_path_buf(),
            protected_locations,
            user_profile,
            tool_managed_disks: Vec::new(),
            sync_roots: Some(Vec::new()),
            unread_paths: None,
            finished: false,
            root_project_file,
            folders: Vec::new(),
            folder_indices: HashMap::new(),
            project_files: HashMap::new(),
            hard_linked_files: HashMap::new(),
            changed: false,
        }
    }

    pub(crate) fn with_tool_managed_disks(mut self, disks: Vec<ToolManagedDisk>) -> Self {
        self.tool_managed_disks = disks;
        self
    }

    fn selection_blocked(&self, path: &Path) -> bool {
        self.tool_managed_disks
            .iter()
            .any(|disk| path_is_within(&disk.path, path))
    }

    pub(crate) fn set_sync_roots(&mut self, sync_roots: Option<Vec<PathBuf>>) {
        self.sync_roots = sync_roots;
    }

    pub(crate) fn visit_cloud_only(&mut self, path: &Path) {
        for folder in self.folders_containing(path) {
            self.folders[folder].contains_cloud_only = true;
            self.changed = true;
        }
    }

    pub(crate) fn visit_folder(&mut self, path: PathBuf) {
        if let Some(class) = class_for_path(&path)
            && can_surface(&path, &self.root, &self.protected_locations)
        {
            self.folder_index(&path, class);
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
        if is_project_file(&path)
            && let Some(parent) = path.parent()
        {
            self.project_files
                .entry(parent.to_path_buf())
                .or_default()
                .record(path.clone());
            self.changed = true;
        }

        let containing = self.folders_containing(&path);
        if is_database(&path) {
            for &folder in &containing {
                self.folders[folder].databases.push(path.clone());
            }
        }
        let estimate = RecoveryEstimate::of_file(logical_size, allocated_size);
        match (file_id, hard_link_count) {
            (Some(_), None) => {}
            (Some(file_id), Some(link_count)) if link_count > 1 => {
                let file =
                    self.hard_linked_files
                        .entry(file_id)
                        .or_insert_with(|| HardLinkedFile {
                            estimate,
                            hard_link_count: link_count,
                            names: Vec::new(),
                        });
                file.hard_link_count = file.hard_link_count.max(link_count);
                if let Some(&folder) = containing.first() {
                    file.names.push(folder);
                    self.changed = true;
                }
            }
            (file_id, link_count) => {
                if file_id.is_none() && link_count.is_some_and(|count| count > 1) {
                    return;
                }
                if let Some(&folder) = containing.first() {
                    self.folders[folder].single_named.add(estimate);
                    self.changed = true;
                }
            }
        }
    }

    /// The candidates found so far, if they have changed since the last call.
    pub(crate) fn list_if_changed(&mut self) -> Option<BuildOutputs> {
        std::mem::take(&mut self.changed).then(|| self.snapshot(RowOrder::AsFound))
    }

    /// The finished candidate list, largest estimate first.
    pub(crate) fn finish(mut self, cancelled: bool, unread_paths: &[PathBuf]) -> BuildOutputs {
        self.finished = true;
        if !cancelled {
            self.unread_paths = Some(unread_paths.to_vec());
        }
        self.snapshot(RowOrder::LargestFirst)
    }

    fn snapshot(&self, order: RowOrder) -> BuildOutputs {
        let mut listed = self.list(order, false);
        if listed.len() < self.folders.len() {
            listed.all_candidates = Some(Box::new(self.list(order, true)));
        }
        listed
    }

    fn list(&self, order: RowOrder, include_hidden: bool) -> BuildOutputs {
        // Outer folders are settled first: a folder's place depends on them.
        let mut outer_first: Vec<usize> = (0..self.folders.len()).collect();
        outer_first.sort_by_key(|&index| self.folders[index].path.components().count());

        // Evidence stays `None` for a folder hidden inside a build folder that
        // has its project file.
        let mut evidence = vec![None; self.folders.len()];
        // The nearest listed folder containing each folder.
        let mut above = vec![None; self.folders.len()];
        // The listed folder that removes each folder's files: itself, unless hidden.
        let mut holder: Vec<usize> = (0..self.folders.len()).collect();
        for index in outer_first {
            let folder = &self.folders[index];
            for ancestor in folder.path.ancestors().skip(1) {
                if let Some(&outer) = self.folder_indices.get(ancestor)
                    && let Some(outer_evidence) = &evidence[outer]
                {
                    above[index].get_or_insert(outer);
                    if include_hidden {
                        break;
                    }
                    if matches!(outer_evidence, BuildOutputEvidence::ProjectFile(_)) {
                        holder[index] = outer;
                        break;
                    }
                }
                if ancestor == self.root {
                    break;
                }
            }
            if holder[index] == index {
                evidence[index] = Some(self.evidence(folder));
            }
        }

        // Hard-linked files with every name inside a found folder.
        let mut hard_linked: BTreeMap<Vec<usize>, RecoveryEstimate> = BTreeMap::new();
        for file in self.hard_linked_files.values() {
            if file.names.len() as u64 >= file.hard_link_count {
                let mut names: Vec<usize> = file.names.iter().map(|&name| holder[name]).collect();
                names.sort_unstable();
                hard_linked.entry(names).or_default().add(file.estimate);
            }
        }

        // What removing each folder alone would free.
        // A hidden folder belongs to its listed holder. Keep the direct amounts
        // separate from the totals used for each row so nested exclusions work.
        let mut direct = vec![RecoveryEstimate::default(); self.folders.len()];
        for (index, folder) in self.folders.iter().enumerate() {
            direct[holder[index]].add(folder.single_named);
        }
        let mut alone = vec![RecoveryEstimate::default(); self.folders.len()];
        for (index, estimate) in direct.iter().enumerate() {
            if holder[index] == index {
                for ancestor in std::iter::successors(Some(index), |&inner| above[inner]) {
                    alone[ancestor].add(*estimate);
                }
            }
        }
        for (names, estimate) in &hard_linked {
            let mut names_inside: HashMap<usize, usize> = HashMap::new();
            for &name in names {
                for folder in std::iter::successors(Some(name), |&inner| above[inner]) {
                    *names_inside.entry(folder).or_default() += 1;
                }
            }
            for (folder, count) in names_inside {
                if count == names.len() {
                    alone[folder].add(*estimate);
                }
            }
        }

        let mut listed: Vec<(usize, BuildOutputEvidence)> = evidence
            .into_iter()
            .enumerate()
            .filter_map(|(index, evidence)| Some((index, evidence?)))
            .collect();
        if let RowOrder::LargestFirst = order {
            listed.sort_by(|(left, _), (right, _)| {
                alone[*right]
                    .estimated_recoverable_bytes
                    .cmp(&alone[*left].estimated_recoverable_bytes)
                    .then_with(|| self.folders[*left].path.cmp(&self.folders[*right].path))
            });
        }

        let mut position = vec![0; self.folders.len()];
        for (at, (index, _)) in listed.iter().enumerate() {
            position[*index] = at;
        }
        let parents = listed
            .iter()
            .map(|(index, _)| above[*index].map(|outer| position[outer]))
            .collect();
        let single_named = listed.iter().map(|(index, _)| direct[*index]).collect();
        let candidates: Vec<_> = listed
            .into_iter()
            .map(|(index, evidence)| BuildOutputCandidate {
                path: self.folders[index].path.clone(),
                class: self.folders[index].class,
                estimated_recoverable_bytes: alone[index].estimated_recoverable_bytes,
                logical_bytes: alone[index].logical_bytes,
                approximate_size: alone[index].approximate_size,
                logical_size_differs: alone[index].logical_size_differs,
                preselection: self.preselection(&self.folders[index], &evidence),
                is_synced: self.is_synced(&self.folders[index].path),
                selection_block: if self.selection_blocked(&self.folders[index].path) {
                    Some(BuildOutputSelectionBlock::ToolManagedDisk)
                } else if self.folders[index].contains_cloud_only {
                    Some(BuildOutputSelectionBlock::CloudOnlyContents)
                } else if self.sync_roots.is_none() {
                    Some(BuildOutputSelectionBlock::SyncStatusUnavailable)
                } else if self.finished && !self.contents_complete(&self.folders[index].path) {
                    Some(BuildOutputSelectionBlock::IncompleteContents)
                } else {
                    None
                },
                contents_complete: self.contents_complete(&self.folders[index].path),
                evidence,
                parent: above[index].map(|outer| self.folders[outer].path.clone()),
                databases: self.folders[index].databases.clone(),
            })
            .collect();

        BuildOutputs {
            positions: candidates
                .iter()
                .enumerate()
                .map(|(at, candidate)| (candidate.path.clone(), at))
                .collect(),
            candidates,
            parents,
            single_named,
            hard_linked: hard_linked
                .into_iter()
                .map(|(names, estimate)| HardLinkedSpace {
                    names: names.into_iter().map(|name| position[name]).collect(),
                    estimate,
                })
                .collect(),
            all_candidates: None,
        }
    }

    fn evidence(&self, folder: &FoundFolder) -> BuildOutputEvidence {
        folder
            .path
            .parent()
            .and_then(|parent| self.project_files.get(parent))
            .and_then(|files| files.matching(folder.class))
            .or_else(|| {
                self.root_project_file
                    .as_ref()
                    .filter(|_| folder.path == self.root)
            })
            .map_or(BuildOutputEvidence::NameOnly, |file| {
                BuildOutputEvidence::ProjectFile(file.clone())
            })
    }

    fn preselection(
        &self,
        folder: &FoundFolder,
        evidence: &BuildOutputEvidence,
    ) -> BuildOutputPreselection {
        use BuildOutputPreselection as Preselection;
        let path = &folder.path;
        if self.selection_blocked(path) {
            return Preselection::ContainsToolManagedDisk;
        }
        if self.is_synced(path) {
            return Preselection::SyncedLocation;
        }
        if path == &self.root {
            return Preselection::ScanRoot;
        }
        if matches!(evidence, BuildOutputEvidence::NameOnly) {
            return Preselection::NameOnly;
        }
        if self
            .protected_locations
            .roots
            .iter()
            .chain(&self.protected_locations.locked_roots)
            .any(|root| path_is_within(path, root) || path_is_within(root, path))
        {
            return Preselection::ProtectedLocation;
        }
        let Some(profile) = &self.user_profile else {
            return Preselection::UnknownProfile;
        };
        let in_profile_location = path_is_within(profile, path)
            || relative_first_component(path, profile).is_some_and(|first| {
                let name = first.to_string_lossy();
                name.eq_ignore_ascii_case("AppData") || name.starts_with('.')
            });
        if in_profile_location {
            return Preselection::ProfileLocation;
        }
        if !folder.databases.is_empty() {
            return Preselection::ContainsDatabase;
        }
        let Some(unread_paths) = &self.unread_paths else {
            return Preselection::Incomplete;
        };
        if unread_paths
            .iter()
            .any(|unread| path_is_within(unread, path) || path_is_within(path, unread))
        {
            return Preselection::Incomplete;
        }
        Preselection::Eligible
    }

    fn contents_complete(&self, path: &Path) -> bool {
        self.unread_paths
            .as_ref()
            .is_some_and(|unread| !unread.iter().any(|entry| paths_overlap(entry, path)))
    }

    fn is_synced(&self, path: &Path) -> bool {
        self.sync_roots
            .as_ref()
            .is_some_and(|roots| roots.iter().any(|root| paths_overlap(path, root)))
    }

    fn folder_index(&mut self, path: &Path, class: BuildOutputClass) -> usize {
        if let Some(&index) = self.folder_indices.get(path) {
            return index;
        }
        self.changed = true;
        let index = self.folders.len();
        self.folders.push(FoundFolder {
            path: path.to_path_buf(),
            class,
            single_named: RecoveryEstimate::default(),
            databases: Vec::new(),
            contains_cloud_only: false,
        });
        self.folder_indices.insert(path.to_path_buf(), index);
        index
    }

    /// The found folders containing `path`, innermost first. The walker can
    /// report a file before the folder around it, so they are recorded here too.
    fn folders_containing(&mut self, path: &Path) -> Vec<usize> {
        let mut containing = Vec::new();
        let mut folder = path.parent();
        while let Some(path) = folder {
            if let Some(class) = class_for_path(path)
                && can_surface(path, &self.root, &self.protected_locations)
            {
                containing.push(self.folder_index(path, class));
            }
            if path == self.root {
                break;
            }
            folder = path.parent();
        }
        containing
    }
}

/// Whether protection allows `candidate` to be offered, and later removed, by a
/// scan of `scan_root`.
pub(crate) fn can_surface(
    candidate: &Path,
    scan_root: &Path,
    protected_locations: &ProtectedLocations,
) -> bool {
    // A folder candidate would include its entire subtree. Never offer an
    // ancestor that could remove a protected or locked location with it.
    if protected_locations
        .locked_roots
        .iter()
        .any(|locked| paths_overlap(candidate, locked))
    {
        return false;
    }
    protected_locations.roots.iter().all(|protected| {
        !paths_overlap(candidate, protected)
            || (path_is_within(candidate, protected)
                && path_is_within(scan_root, protected)
                && path_is_within(protected, scan_root))
    })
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

pub(crate) fn is_database(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    [".db", ".sqlite", ".sqlite3", ".mdf"]
        .iter()
        .any(|expected| {
            name.get(name.len().saturating_sub(expected.len())..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(expected))
        })
}

// Paths come from the same canonical scan scope. Windows names are
// case-insensitive, including the profile and environment paths.
fn relative_first_component<'a>(path: &'a Path, root: &Path) -> Option<&'a std::ffi::OsStr> {
    let mut parts = path.components();
    for root_part in root.components() {
        let part = parts.next()?;
        if !same_component(part, root_part) {
            return None;
        }
    }
    parts.next().map(|part| part.as_os_str())
}

pub(crate) fn same_path(left: &Path, right: &Path) -> bool {
    path_is_within(left, right) && path_is_within(right, left)
}

pub(crate) fn path_is_within(path: &Path, root: &Path) -> bool {
    let mut parts = path.components();
    root.components().all(|root_part| {
        parts
            .next()
            .is_some_and(|part| same_component(part, root_part))
    })
}

pub(crate) fn same_component(left: Component<'_>, right: Component<'_>) -> bool {
    #[cfg(windows)]
    if let (Component::Prefix(left), Component::Prefix(right)) = (left, right) {
        use std::path::Prefix;
        let drive = |prefix| match prefix {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(letter),
            _ => None,
        };
        if let (Some(left), Some(right)) = (drive(left.kind()), drive(right.kind())) {
            return left.eq_ignore_ascii_case(&right);
        }
    }
    same_name(left.as_os_str(), right.as_os_str())
}

fn same_name(left: &std::ffi::OsStr, right: &std::ffi::OsStr) -> bool {
    let left_text = left.to_string_lossy();
    let right_text = right.to_string_lossy();
    if left_text.is_ascii() && right_text.is_ascii() {
        return left_text.eq_ignore_ascii_case(&right_text);
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

        let left: Vec<_> = left.encode_wide().collect();
        let right: Vec<_> = right.encode_wide().collect();
        // SAFETY: both UTF-16 slices remain valid for the duration of the call.
        unsafe { CompareStringOrdinal(&left, &right, true) == CSTR_EQUAL }
    }
    #[cfg(not(windows))]
    {
        left_text.to_uppercase() == right_text.to_uppercase()
    }
}

pub(crate) fn paths_overlap(left: &Path, right: &Path) -> bool {
    path_is_within(left, right) || path_is_within(right, left)
}

pub(crate) fn class_for_path(path: &Path) -> Option<BuildOutputClass> {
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

pub(crate) fn matching_project_file_in_parent(
    parent: &Path,
    class: BuildOutputClass,
) -> Option<PathBuf> {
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

#[cfg(test)]
mod tests {
    use super::{BuildOutputDiscovery, ProtectedLocations};
    use crate::{Review, TickState};
    use std::path::Path;

    #[test]
    fn late_preselection_keeps_a_manually_unticked_candidate_unticked() {
        let root = Path::new("root");
        let target = root.join("target");
        let mut discovery =
            BuildOutputDiscovery::new(root, ProtectedLocations::default(), Some("profile".into()));
        discovery.visit_file(root.join("Cargo.toml"), 1, Some(1), None, None);
        discovery.visit_file(target.join("output"), 10, Some(10), None, None);
        let mut review = Review::default();
        review.update(discovery.list_if_changed().unwrap());
        assert_eq!(review.tick_state(&target), TickState::Unticked);
        review.set_ticked(&target, true);
        review.set_ticked(&target, false);

        review.update(discovery.finish(false, &[]));
        assert_eq!(review.tick_state(&target), TickState::Unticked);
    }

    #[test]
    fn late_preselection_cannot_override_a_manually_unticked_child() {
        let root = Path::new("root");
        let parent = root.join("target");
        let child = parent.join("node_modules");
        let mut discovery =
            BuildOutputDiscovery::new(root, ProtectedLocations::default(), Some("profile".into()));
        discovery.visit_file(child.join("output"), 10, Some(10), None, None);
        discovery.visit_file(parent.join("package.json"), 1, Some(1), None, None);
        let mut review = Review::default();
        review.update(discovery.list_if_changed().unwrap());
        assert_eq!(review.tick_state(&child), TickState::Unticked);
        review.set_ticked(&child, true);
        review.set_ticked(&child, false);

        discovery.visit_file(root.join("Cargo.toml"), 1, Some(1), None, None);
        review.update(discovery.finish(false, &[]));
        assert_eq!(review.tick_state(&parent), TickState::Unticked);
        assert_eq!(review.selected_recovery().logical_bytes, 0);
    }

    #[test]
    fn late_preselection_cannot_change_anything_inside_a_manually_unticked_parent() {
        let root = Path::new("root");
        let parent = root.join("target");
        let child = parent.join("node_modules");
        let mut discovery =
            BuildOutputDiscovery::new(root, ProtectedLocations::default(), Some("profile".into()));
        discovery.visit_file(child.join("output"), 10, Some(10), None, None);
        discovery.visit_file(parent.join("package.json"), 1, Some(1), None, None);
        let mut review = Review::default();
        review.update(discovery.list_if_changed().unwrap());
        review.set_ticked(&parent, true);
        review.set_ticked(&parent, false);

        review.update(discovery.finish(false, &[]));
        assert_eq!(review.tick_state(&parent), TickState::Unticked);
        assert_eq!(review.tick_state(&child), TickState::Unticked);
    }

    #[test]
    fn late_project_evidence_keeps_a_preserved_child_available() {
        let root = Path::new("root");
        let parent = root.join("target");
        let child = parent.join("bin");
        let mut discovery =
            BuildOutputDiscovery::new(root, ProtectedLocations::default(), Some("profile".into()));
        discovery.visit_file(parent.join("own"), 10, Some(10), None, None);
        discovery.visit_file(child.join("kept"), 20, Some(20), None, None);
        discovery.visit_file(parent.join("shared"), 5, Some(5), Some((1, 2)), Some(2));
        discovery.visit_file(child.join("alias"), 5, Some(5), Some((1, 2)), Some(2));
        let mut review = Review::default();
        review.update(discovery.list_if_changed().unwrap());
        review.set_ticked(&parent, true);
        review.set_ticked(&child, false);
        assert_eq!(review.selected_recovery().logical_bytes, 0);

        discovery.visit_file(root.join("Cargo.toml"), 1, Some(1), None, None);
        let updated = discovery.list_if_changed().unwrap();
        assert_eq!(updated.len(), 1);
        review.update(updated);
        assert_eq!(review.candidates().len(), 2);
        assert_eq!(review.tick_state(&child), TickState::Unticked);
        assert_eq!(review.selected_recovery().logical_bytes, 0);
        let finished = discovery.finish(false, &[]);
        review.update(finished.clone());
        assert_eq!(review.tick_state(&child), TickState::Unticked);
        assert_eq!(review.selected_recovery().logical_bytes, 10);
        review.set_ticked(&parent, false);
        review.set_ticked(&child, true);
        review.update(finished);
        assert_eq!(review.tick_state(&child), TickState::Ticked);
        assert_eq!(review.selected_recovery().logical_bytes, 20);
        review.set_ticked(&parent, true);
        assert_eq!(review.selected_recovery().logical_bytes, 35);
    }

    #[test]
    fn pending_ticks_are_blocked_when_a_folder_cannot_be_fully_read() {
        use crate::BuildOutputSelectionBlock;
        let root = Path::new("root");
        let target = root.join("target");
        for cancelled in [false, true] {
            let mut discovery = BuildOutputDiscovery::new(
                root,
                ProtectedLocations::default(),
                Some("profile".into()),
            );
            discovery.visit_file(target.join("output"), 10, Some(10), None, None);
            let mut review = Review::default();
            review.update(discovery.list_if_changed().unwrap());
            review.set_ticked(&target, true);
            assert_eq!(review.tick_state(&target), TickState::Pending);
            assert_eq!(review.selected_recovery().logical_bytes, 0);
            review.update(discovery.finish(cancelled, &[target.join("unread")]));
            assert_eq!(review.tick_state(&target), TickState::Unticked);
            assert_eq!(
                review.candidates()[0].selection_block,
                Some(BuildOutputSelectionBlock::IncompleteContents)
            );
            review.set_ticked(&target, true);
            assert_eq!(review.tick_state(&target), TickState::Unticked);
            assert_eq!(review.selected_recovery().logical_bytes, 0);
        }
    }
}
