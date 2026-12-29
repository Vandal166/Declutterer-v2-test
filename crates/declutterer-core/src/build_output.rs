use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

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

#[derive(Clone, Debug)]
pub(crate) struct ScannedFile {
    pub path: PathBuf,
    pub logical_size: u64,
    pub allocated_size: Option<u64>,
    pub file_id: Option<(u64, u64)>,
    pub hard_link_count: Option<u64>,
}

#[derive(Default)]
struct CandidateEstimate {
    recoverable_bytes: u64,
    logical_bytes: u64,
    approximate_size: bool,
    logical_size_differs: bool,
}

pub(crate) fn find(
    root: &Path,
    folders: &[PathBuf],
    files: &[ScannedFile],
) -> Vec<BuildOutputCandidate> {
    let mut identities: HashMap<(u64, u64), Vec<&ScannedFile>> = HashMap::new();
    for file in files {
        if let Some(file_id) = file.file_id {
            identities.entry(file_id).or_default().push(file);
        }
    }

    let mut possible: Vec<_> = folders
        .iter()
        .filter_map(|path| class_for_path(path).map(|class| (path.clone(), class)))
        .collect();
    possible.sort_by(|(left, _), (right, _)| {
        left.components()
            .count()
            .cmp(&right.components().count())
            .then_with(|| left.cmp(right))
    });

    let mut candidates: Vec<BuildOutputCandidate> = Vec::new();
    for (path, class) in possible {
        let hidden_by_project_candidate = candidates.iter().any(|parent| {
            matches!(&parent.evidence, BuildOutputEvidence::ProjectFile(_))
                && path != parent.path
                && path.starts_with(&parent.path)
        });
        if hidden_by_project_candidate {
            continue;
        }

        let evidence = matching_project_file(&path, class, root, files)
            .map(BuildOutputEvidence::ProjectFile)
            .unwrap_or(BuildOutputEvidence::NameOnly);
        let parent = candidates
            .iter()
            .filter(|candidate| path != candidate.path && path.starts_with(&candidate.path))
            .max_by_key(|candidate| candidate.path.components().count())
            .map(|candidate| candidate.path.clone());
        let estimate = estimate(&path, files, &identities);

        candidates.push(BuildOutputCandidate {
            path,
            class,
            estimated_recoverable_bytes: estimate.recoverable_bytes,
            logical_bytes: estimate.logical_bytes,
            approximate_size: estimate.approximate_size,
            logical_size_differs: estimate.logical_size_differs,
            evidence,
            parent,
        });
    }

    candidates.sort_by(|left, right| {
        right
            .estimated_recoverable_bytes
            .cmp(&left.estimated_recoverable_bytes)
            .then_with(|| left.path.cmp(&right.path))
    });
    candidates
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

fn matching_project_file(
    candidate: &Path,
    class: BuildOutputClass,
    root: &Path,
    files: &[ScannedFile],
) -> Option<PathBuf> {
    let parent = candidate.parent()?;
    let scanned_match = files
        .iter()
        .filter(|file| file.path.parent() == Some(parent))
        .filter(|file| matches_project_file(class, &file.path))
        .map(|file| file.path.clone())
        .min();
    scanned_match.or_else(|| {
        (candidate == root)
            .then(|| matching_project_file_in_parent(parent, class))
            .flatten()
    })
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

fn estimate(
    candidate: &Path,
    files: &[ScannedFile],
    identities: &HashMap<(u64, u64), Vec<&ScannedFile>>,
) -> CandidateEstimate {
    let mut estimate = CandidateEstimate::default();
    let mut seen_file_ids = HashSet::new();

    for file in files.iter().filter(|file| file.path.starts_with(candidate)) {
        if let Some(file_id) = file.file_id {
            if !seen_file_ids.insert(file_id) {
                continue;
            }
            // Removing one hard-link name does not reclaim the file while an
            // alias outside this candidate remains.
            let Some(aliases) = identities.get(&file_id) else {
                continue;
            };
            if aliases
                .iter()
                .any(|alias| !alias.path.starts_with(candidate))
            {
                continue;
            }
            let aliases_in_candidate = aliases
                .iter()
                .filter(|alias| alias.path.starts_with(candidate))
                .count() as u64;
            let known_link_count = aliases
                .iter()
                .filter_map(|alias| alias.hard_link_count)
                .max();
            if known_link_count.is_none_or(|link_count| link_count > aliases_in_candidate) {
                continue;
            }
        } else if file
            .hard_link_count
            .is_some_and(|link_count| link_count > 1)
        {
            // Without a stable identity, multiple names cannot be proven to be
            // entirely contained by this candidate or safely counted once.
            continue;
        }

        match file.allocated_size {
            Some(allocated) => {
                estimate.recoverable_bytes = estimate.recoverable_bytes.saturating_add(allocated);
                estimate.logical_size_differs |= allocated != file.logical_size;
            }
            None => {
                estimate.recoverable_bytes =
                    estimate.recoverable_bytes.saturating_add(file.logical_size);
                estimate.approximate_size = true;
            }
        }
        estimate.logical_bytes = estimate.logical_bytes.saturating_add(file.logical_size);
    }

    estimate
}
