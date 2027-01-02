//! Checks a typed path before anything is scanned.

use std::{
    borrow::Cow,
    fmt, fs, io,
    path::{Path, PathBuf},
};

/// A readable path for the interface. Keep the original path for filesystem operations.
pub fn display_path(path: &Path) -> Cow<'_, str> {
    let text = path.to_string_lossy();
    match without_verbatim_prefix(&text) {
        Some(plain) => Cow::Owned(plain.to_owned()),
        None => text,
    }
}

use crate::{Environment, VolumeKind};

/// A folder that passed the checks. Nothing has been scanned yet.
#[derive(Clone, Debug)]
pub struct ScanPlan {
    /// Fully resolved. On Windows it keeps the `\\?\` form, so that long names,
    /// and names ending in a dot or space, are read exactly.
    pub(crate) root: PathBuf,
}

impl ScanPlan {
    /// The folder to show the user: where the typed path actually leads.
    pub fn folder(&self) -> &Path {
        self.root
            .to_str()
            .and_then(without_verbatim_prefix)
            .map_or(&self.root, Path::new)
    }
}

/// One level of folders available at a checked local path.
#[derive(Debug)]
pub struct FolderListing {
    /// The current folder in a user-facing path form.
    pub folder: PathBuf,
    /// Child folders only. Files and links are not navigation targets.
    pub folders: Vec<PathBuf>,
    plan: ScanPlan,
}

impl FolderListing {
    /// Exact path used for navigation, including Windows verbatim prefixes.
    pub fn path(&self) -> &Path {
        &self.plan.root
    }
}

/// Why a typed path cannot be scanned.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    NotAFullPath,
    Network,
    NotFixedOrRemovable,
    NotFound,
    NotAFolder,
    CloudOnly,
    CannotOpen(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("Type or paste the folder to scan."),
            Self::NotAFullPath => {
                f.write_str(r"Type the full path, for example C:\Users\you\Downloads.")
            }
            Self::Network => f.write_str(
                "Network folders, mapped drives and device paths cannot be scanned. \
                 Choose a folder on a local drive.",
            ),
            Self::NotFixedOrRemovable => {
                f.write_str("Only folders on fixed or removable drives can be scanned.")
            }
            Self::NotFound => f.write_str("There is no folder at this path."),
            Self::NotAFolder => f.write_str("This is a file, not a folder."),
            Self::CloudOnly => {
                f.write_str("This folder is cloud-only. Scanning it could download content.")
            }
            Self::CannotOpen(error) => write!(f, "This folder cannot be opened: {error}"),
        }
    }
}

pub(crate) fn check(typed: &str, environment: &impl Environment) -> Result<ScanPlan, Refusal> {
    let typed = unquoted(typed);
    if typed.is_empty() {
        return Err(Refusal::Empty);
    }
    check_path(Path::new(typed), environment)
}

pub(crate) fn check_path(path: &Path, environment: &impl Environment) -> Result<ScanPlan, Refusal> {
    // Decided from the text alone: opening `\\server\share` would contact the server.
    let display = path.to_string_lossy();
    if starts_with_two_separators(without_verbatim_prefix(&display).unwrap_or(&display)) {
        return Err(Refusal::Network);
    }
    if !path.is_absolute() {
        return Err(Refusal::NotAFullPath);
    }
    // Ask before opening, so that a mapped drive is never touched.
    if environment.volume_kind(path) == VolumeKind::Network {
        return Err(Refusal::Network);
    }

    if has_cloud_only_ancestor(path, environment) {
        return Err(Refusal::CloudOnly);
    }
    let root = fs::canonicalize(path).map_err(refusal_from_io)?;
    if has_cloud_only_ancestor(&root, environment) {
        return Err(Refusal::CloudOnly);
    }
    // A link, junction or substituted drive may lead somewhere else, so ask again.
    match environment.volume_kind(&root) {
        VolumeKind::Fixed | VolumeKind::Removable => {}
        VolumeKind::Network => return Err(Refusal::Network),
        VolumeKind::Other => return Err(Refusal::NotFixedOrRemovable),
    }
    if !root.is_dir() {
        return Err(Refusal::NotAFolder);
    }
    // An unreadable folder would otherwise scan as an empty one.
    fs::read_dir(&root).map_err(refusal_from_io)?;

    Ok(ScanPlan { root })
}

pub(crate) fn browse(
    typed: &str,
    environment: &impl Environment,
) -> Result<FolderListing, Refusal> {
    let plan = check(typed, environment)?;
    list_folders(plan)
}

pub(crate) fn browse_path(
    path: &Path,
    environment: &impl Environment,
) -> Result<FolderListing, Refusal> {
    let plan = check_path(path, environment)?;
    list_folders(plan)
}

fn list_folders(plan: ScanPlan) -> Result<FolderListing, Refusal> {
    let mut folders = Vec::new();
    for entry in fs::read_dir(&plan.root).map_err(refusal_from_io)? {
        let entry = entry.map_err(refusal_from_io)?;
        let file_type = entry.file_type().map_err(refusal_from_io)?;
        if file_type.is_dir() && !file_type.is_symlink() {
            folders.push(entry.path());
        }
    }
    folders.sort();

    Ok(FolderListing {
        folder: plan.folder().to_path_buf(),
        folders,
        plan,
    })
}

/// Check from the drive root down before opening a typed path. Entering a
/// cloud-only directory can otherwise fetch its contents just to resolve a child.
pub(crate) fn has_cloud_only_ancestor(
    path: &Path,
    environment: &(impl Environment + ?Sized),
) -> bool {
    let mut ancestors: Vec<_> = path.ancestors().collect();
    ancestors.reverse();
    ancestors
        .into_iter()
        .any(|ancestor| environment.is_cloud_only(ancestor, None))
}

fn refusal_from_io(error: io::Error) -> Refusal {
    match error.kind() {
        io::ErrorKind::NotFound => Refusal::NotFound,
        _ => Refusal::CannotOpen(error.to_string()),
    }
}

/// Explorer's "Copy as path" wraps the path in quotes.
fn unquoted(typed: &str) -> &str {
    let typed = typed.trim();
    typed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(typed)
}

/// The plain form of `\\?\C:\...`. `None` for every other path.
fn without_verbatim_prefix(path: &str) -> Option<&str> {
    let plain = path.strip_prefix(r"\\?\")?;
    matches!(plain.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic()).then_some(plain)
}

/// `\\server\share`, `\\?\UNC\...` and device paths such as `\\.\C:`.
fn starts_with_two_separators(path: &str) -> bool {
    matches!(path.as_bytes(), [b'\\' | b'/', b'\\' | b'/', ..])
}

#[cfg(test)]
mod tests {
    use super::display_path;
    use std::path::Path;

    #[test]
    fn displays_local_verbatim_paths_without_changing_the_original() {
        let path = Path::new(r"\\?\F:\Microsoft Visual Studio\2022\Community\VB\Bin");
        assert_eq!(
            display_path(path),
            r"F:\Microsoft Visual Studio\2022\Community\VB\Bin"
        );
        assert_eq!(
            path.as_os_str(),
            r"\\?\F:\Microsoft Visual Studio\2022\Community\VB\Bin"
        );
        assert_eq!(
            display_path(Path::new(r"F:\project\bin")),
            r"F:\project\bin"
        );
        assert_eq!(
            display_path(Path::new(r"\\?\UNC\server\share")),
            r"\\?\UNC\server\share"
        );
    }
}
