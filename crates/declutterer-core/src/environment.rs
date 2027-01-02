use std::{
    io,
    path::{Path, PathBuf},
};

/// Whether the Recycle Bin can be offered for a path's volume.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecycleBinStatus {
    Available,
    Unavailable(String),
}

/// Locations whose contents are protected from cleanup discovery.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtectedLocations {
    /// Roots that may be opted into by selecting that exact folder as the scan root.
    pub roots: Vec<PathBuf>,
    /// Roots that stay protected even when selected as the scan root.
    pub locked_roots: Vec<PathBuf>,
}

/// Capacity and total free space reported by the operating system for a drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriveSpace {
    pub capacity_bytes: u64,
    pub free_bytes: u64,
}

/// A fixed or removable drive offered on the start screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveInfo {
    pub root: PathBuf,
    pub kind: VolumeKind,
    /// Space can be unavailable if Windows cannot query a drive's capacity.
    pub space: Option<DriveSpace>,
}

/// What the core needs to know about the machine. Tests supply their own.
pub trait Environment: Send + Sync + 'static {
    /// The kind of volume an absolute path is on. Must not touch the network.
    fn volume_kind(&self, path: &Path) -> VolumeKind;

    /// Check the volume's current Recycle Bin settings before offering a move.
    fn recycle_bin_status(&self, _path: &Path) -> RecycleBinStatus {
        RecycleBinStatus::Unavailable("The Recycle Bin is unavailable".into())
    }

    /// Move only to the Recycle Bin. Implementations must never delete on failure.
    fn move_to_recycle_bin(&self, _path: &Path) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "The Recycle Bin is unavailable",
        ))
    }

    /// Protected application and system roots recognized on this machine.
    fn protected_locations(&self) -> ProtectedLocations {
        ProtectedLocations::default()
    }

    /// Roots registered with Windows sync providers.
    /// None means Windows could not report its registered sync roots.
    fn sync_roots(&self) -> Option<Vec<PathBuf>> {
        Some(Vec::new())
    }

    /// Whether an entry requires fetching data from a remote store. The walker
    /// supplies Windows directory-entry attributes when already available.
    /// Callers without those attributes can pass None.
    fn is_cloud_only(&self, _path: &Path, _attributes: Option<u32>) -> bool {
        false
    }

    /// The user's profile directory, when known.
    fn user_profile(&self) -> Option<PathBuf> {
        None
    }

    /// Logical roots present on this machine. `Session` filters out network
    /// and other non-local volume kinds before showing them to the user.
    fn drive_roots(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    /// Docker and WSL disks on the drive containing the scan root.
    fn tool_managed_disks(&self, _scan_root: &Path) -> Vec<crate::ToolManagedDisk> {
        Vec::new()
    }

    /// Capacity and free space of the drive holding `root`, a drive root or any
    /// folder on it, when the operating system can read it.
    fn drive_space(&self, _root: &Path) -> Option<DriveSpace> {
        None
    }

    /// Asked immediately before a file, folder or link is removed. The default
    /// refuses, so nothing is removed on a machine that has not opted in.
    fn permits_removal(&self, _path: &Path) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeKind {
    Fixed,
    Removable,
    /// A mapped drive or other network volume.
    Network,
    /// Anything else, such as an optical disc, a RAM disk or an unknown drive.
    Other,
}

/// The machine the app is running on.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemEnvironment;

#[cfg(windows)]
impl Environment for SystemEnvironment {
    fn recycle_bin_status(&self, path: &Path) -> RecycleBinStatus {
        crate::recycle_bin::status(path)
    }

    fn move_to_recycle_bin(&self, path: &Path) -> io::Result<()> {
        crate::recycle_bin::move_item(path)
    }

    fn volume_kind(&self, path: &Path) -> VolumeKind {
        use std::path::{Component, Prefix};

        use windows::{
            Win32::{
                Storage::FileSystem::GetDriveTypeW,
                System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE},
            },
            core::HSTRING,
        };

        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return VolumeKind::Other;
        };
        let volume = match prefix.kind() {
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => return VolumeKind::Network,
            Prefix::VerbatimDisk(letter) => format!(r"{}:\", char::from(letter)),
            _ => format!(r"{}\", prefix.as_os_str().to_string_lossy()),
        };
        // SAFETY: `HSTRING` is a NUL-terminated UTF-16 string that outlives the call.
        // The call reads only the local drive table, even for a mapped drive.
        match unsafe { GetDriveTypeW(&HSTRING::from(volume)) } {
            DRIVE_FIXED => VolumeKind::Fixed,
            DRIVE_REMOVABLE => VolumeKind::Removable,
            DRIVE_REMOTE => VolumeKind::Network,
            _ => VolumeKind::Other,
        }
    }

    fn drive_roots(&self) -> Vec<PathBuf> {
        use windows::Win32::Storage::FileSystem::GetLogicalDrives;

        // SAFETY: this reads the process's logical-drive bitmask and takes no pointers.
        let mask = unsafe { GetLogicalDrives() };
        (0..26)
            .filter(|index| mask & (1u32 << index) != 0)
            .map(|index| PathBuf::from(format!("{}:\\", char::from(b'A' + index as u8))))
            .collect()
    }

    fn drive_space(&self, root: &Path) -> Option<DriveSpace> {
        use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};

        let root = HSTRING::from(root.to_string_lossy().as_ref());
        let mut available_to_caller = 0;
        let mut capacity = 0;
        let mut free = 0;
        // SAFETY: all output pointers refer to live local integers for this call.
        unsafe {
            GetDiskFreeSpaceExW(
                &root,
                Some(&mut available_to_caller),
                Some(&mut capacity),
                Some(&mut free),
            )
            .ok()?;
        }
        Some(DriveSpace {
            capacity_bytes: capacity,
            free_bytes: free,
        })
    }

    fn tool_managed_disks(&self, scan_root: &Path) -> Vec<crate::ToolManagedDisk> {
        crate::tool_managed::system_disks(scan_root)
    }

    /// The core has already re-checked the item. Only the Windows machine opts
    /// in, as only its removal guards against a folder being swapped mid-way.
    fn permits_removal(&self, _path: &Path) -> bool {
        true
    }

    fn sync_roots(&self) -> Option<Vec<PathBuf>> {
        system_sync_roots()
    }

    fn is_cloud_only(&self, path: &Path, attributes: Option<u32>) -> bool {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
        };
        let attributes = attributes.or_else(|| {
            std::fs::symlink_metadata(path)
                .ok()
                .map(|metadata| metadata.file_attributes())
        });
        let remote = FILE_ATTRIBUTE_OFFLINE.0
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0
            | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;
        attributes.is_some_and(|attributes| attributes & remote != 0)
    }

    fn protected_locations(&self) -> ProtectedLocations {
        system_protected_locations()
    }

    fn user_profile(&self) -> Option<PathBuf> {
        let profile = std::env::var_os("USERPROFILE").filter(|value| !value.is_empty())?;
        std::fs::canonicalize(PathBuf::from(profile)).ok()
    }
}

#[cfg(windows)]
fn system_sync_roots() -> Option<Vec<PathBuf>> {
    use windows::{
        Storage::{
            IStorageItem,
            Provider::{
                IStorageProviderSyncRootManagerStatics, StorageProviderSyncRootInfo,
                StorageProviderSyncRootManager,
            },
        },
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        core::Interface,
    };

    // SAFETY: this runs on the scan worker. Balance successful initialization
    // after all WinRT objects have been released.
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        return None;
    }
    let roots = (|| {
        // The generated static method caches its activation factory across
        // apartments. Acquire and release it within this apartment instead.
        let factory = windows::core::imp::load_factory::<
            StorageProviderSyncRootManager,
            IStorageProviderSyncRootManagerStatics,
        >()
        .ok()?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: the factory implements this vtable and raw is a valid output
        // pointer for the returned IVectorView.
        unsafe {
            (Interface::vtable(&factory).GetCurrentSyncRoots)(Interface::as_raw(&factory), &mut raw)
        }
        .ok()
        .ok()?;
        // SAFETY: the successful call returned an owned IVectorView reference.
        let registered: windows_collections::IVectorView<StorageProviderSyncRootInfo> =
            unsafe { windows::core::Type::from_abi(raw) }.ok()?;
        let mut roots = Vec::new();
        for index in 0..registered.Size().ok()? {
            let item = registered
                .GetAt(index)
                .ok()?
                .Path()
                .ok()?
                .cast::<IStorageItem>()
                .ok()?
                .Path()
                .ok()?;
            if item.is_empty() {
                return None;
            }
            // Network roots cannot overlap the local volumes we scan. Never
            // open them to resolve their spelling.
            let path = PathBuf::from(item.to_string());
            match SystemEnvironment.volume_kind(&path) {
                VolumeKind::Network => continue,
                VolumeKind::Fixed | VolumeKind::Removable => {
                    roots.push(normalize_sync_root(&path)?);
                }
                VolumeKind::Other => return None,
            }
        }
        Some(roots)
    })();
    // SAFETY: matches the successful RoInitialize above.
    unsafe { RoUninitialize() };
    roots
}

/// Resolve registered roots to the same spelling as scan paths. Check every
/// ancestor first so resolution cannot follow a junction or open a remote
/// placeholder. An unknown root makes sync status unavailable for the scan.
#[cfg(windows)]
fn normalize_sync_root(path: &Path) -> Option<PathBuf> {
    use std::{
        os::windows::fs::MetadataExt,
        path::{Component, Prefix},
    };
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    if !matches!(path.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        || !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return None;
    }
    let mut ancestors: Vec<_> = path.ancestors().collect();
    ancestors.reverse();
    for ancestor in ancestors {
        let metadata = std::fs::symlink_metadata(ancestor).ok()?;
        let attributes = metadata.file_attributes();
        if SystemEnvironment.is_cloud_only(ancestor, Some(attributes)) {
            return None;
        }
        if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
            && !crate::walker::reparse_tag(ancestor).is_some_and(crate::walker::is_cloud_tag)
        {
            return None;
        }
    }
    let normalized = std::fs::canonicalize(path).ok()?;
    matches!(
        SystemEnvironment.volume_kind(&normalized),
        VolumeKind::Fixed | VolumeKind::Removable
    )
    .then_some(normalized)
}

#[cfg(windows)]
fn system_protected_locations() -> ProtectedLocations {
    fn environment_path(name: &str) -> Option<PathBuf> {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    }

    fn canonical_or_original(path: PathBuf) -> PathBuf {
        std::fs::canonicalize(&path).unwrap_or(path)
    }

    fn push_unique(paths: &mut Vec<PathBuf>, path: PathBuf) {
        let path = canonical_or_original(path);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }

    let windows_root = environment_path("WINDIR").or_else(|| environment_path("SYSTEMROOT"));
    let mut roots = Vec::new();
    for variable in [
        "WINDIR",
        "SYSTEMROOT",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
    ] {
        if let Some(path) = environment_path(variable) {
            push_unique(&mut roots, path);
        }
    }
    if let Some(path) = environment_path("PROGRAMDATA") {
        push_unique(&mut roots, path);
    }
    if let Some(path) = environment_path("LOCALAPPDATA") {
        push_unique(&mut roots, path.join("Programs"));
    }
    if let Some(path) = environment_path("USERPROFILE") {
        for folder in [".vscode", ".vscode-insiders", ".cursor"] {
            push_unique(&mut roots, path.join(folder));
        }
    }
    if let Some(path) = environment_path("APPDATA") {
        push_unique(&mut roots, path.join("npm"));
    }

    let mut locked_roots = Vec::new();
    if let Some(path) = windows_root {
        push_unique(&mut locked_roots, path.join("Installer"));
    }
    if let Some(path) = environment_path("PROGRAMDATA") {
        push_unique(&mut locked_roots, path.join("Package Cache"));
    }

    ProtectedLocations {
        roots,
        locked_roots,
    }
}

/// v1 is Windows-only. This lets the core build and be tested elsewhere,
/// where network volumes are not detected.
#[cfg(not(windows))]
impl Environment for SystemEnvironment {
    fn volume_kind(&self, _path: &Path) -> VolumeKind {
        VolumeKind::Fixed
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::normalize_sync_root;
    use std::{fs, process::Command};
    use tempfile::TempDir;

    #[test]
    fn sync_root_normalization_rejects_junction_ancestors() {
        let fixture = TempDir::new().unwrap();
        let target = fixture.path().join("target");
        let junction = fixture.path().join("junction");
        fs::create_dir_all(target.join("child")).unwrap();
        assert_eq!(normalize_sync_root(&target), fs::canonicalize(&target).ok());
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&target)
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(normalize_sync_root(&junction), None);
        assert_eq!(normalize_sync_root(&junction.join("child")), None);
    }
}
