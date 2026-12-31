use std::path::PathBuf;

/// A Docker or WSL virtual disk. These files are never cleanup candidates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolManagedDisk {
    pub path: PathBuf,
    pub kind: ToolManagedDiskKind,
    /// Storage allocated on the host drive, when Windows can report it.
    pub allocated_bytes: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToolManagedDiskKind {
    Docker,
    Wsl { distribution: String },
}

impl ToolManagedDisk {
    /// Manual instructions only. The application never executes these commands.
    pub fn shrink_steps(&self) -> Vec<String> {
        match &self.kind {
            ToolManagedDiskKind::Wsl { distribution } => {
                let argument = if distribution.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c)) {
                    distribution.clone()
                } else {
                    format!("'{}'", distribution.replace('\'', "''"))
                };
                vec![
                    format!("Clean files inside the {distribution} distribution first."),
                    format!("Run wsl --manage {argument} --compact (WSL 3.0.1 or newer). This stops the distribution."),
                ]
            }
            ToolManagedDiskKind::Docker => vec![
                "Run docker system prune to remove unused Docker data. Do not add --volumes. Review the prompt before proceeding.".into(),
                "Quit Docker Desktop.".into(),
                "Run wsl --shutdown.".into(),
                format!(
                    "In diskpart, run select vdisk file=\"{}\", then compact vdisk.",
                    crate::display_path(&self.path)
                ),
            ],
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn system_disks(_: &std::path::Path) -> Vec<ToolManagedDisk> {
    Vec::new()
}

#[cfg(windows)]
pub(crate) fn system_disks(scan_root: &std::path::Path) -> Vec<ToolManagedDisk> {
    use crate::{Environment, SystemEnvironment, VolumeKind};

    let environment = SystemEnvironment;
    let mut disks: Vec<ToolManagedDisk> = Vec::new();
    let mut add = |path: PathBuf, kind: ToolManagedDiskKind| {
        // Check the volume before making filesystem calls, avoiding mapped drives and UNC paths.
        if !matches!(
            environment.volume_kind(&path),
            VolumeKind::Fixed | VolumeKind::Removable
        ) {
            return;
        }
        // Check each component before accessing the next. Keep the checked
        // spelling so canonicalization cannot follow a reparse point.
        if !safe_local_file(&path) {
            return;
        }
        if !same_drive(&path, scan_root)
            || !matches!(
                environment.volume_kind(&path),
                VolumeKind::Fixed | VolumeKind::Removable
            )
            || disks
                .iter()
                .any(|disk| crate::build_output::same_path(&disk.path, &path))
        {
            return;
        }
        let allocated_bytes = allocated_bytes(&path);
        disks.push(ToolManagedDisk {
            path,
            kind,
            allocated_bytes,
        });
    };

    for (name, base, filename) in registered_distributions() {
        let kind = if name.eq_ignore_ascii_case("docker-desktop")
            || name.eq_ignore_ascii_case("docker-desktop-data")
        {
            ToolManagedDiskKind::Docker
        } else {
            ToolManagedDiskKind::Wsl { distribution: name }
        };
        add(base.join(filename), kind);
    }

    // Docker can move its data disk independently of registered WSL distributions.
    // Probe only documented/default and configured locations, without walking a drive.
    let mut folders = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        folders.push(PathBuf::from(local).join("Docker").join("wsl"));
    }
    if let Some(roaming) = std::env::var_os("APPDATA") {
        let settings = PathBuf::from(roaming).join("Docker");
        for name in ["settings-store.json", "settings.json"] {
            if let Some(folder) = docker_data_folder(&settings.join(name)) {
                folders.push(folder);
            }
        }
    }
    if let Some(program_data) = std::env::var_os("PROGRAMDATA") {
        add(
            PathBuf::from(program_data)
                .join("DockerDesktop")
                .join("vm-data")
                .join("DockerDesktop.vhdx"),
            ToolManagedDiskKind::Docker,
        );
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        add(
            PathBuf::from(local)
                .join("Docker")
                .join("vm-data")
                .join("DockerDesktop.vhdx"),
            ToolManagedDiskKind::Docker,
        );
    }
    for folder in folders {
        for relative in [
            "DockerDesktop.vhdx",
            "vm-data/DockerDesktop.vhdx",
            "docker_data.vhdx",
            "disk/docker_data.vhdx",
            "wsl/disk/docker_data.vhdx",
            "distro/ext4.vhdx",
            "data/ext4.vhdx",
            "main/ext4.vhdx",
        ] {
            add(folder.join(relative), ToolManagedDiskKind::Docker);
        }
    }
    disks.sort_by(|left, right| left.path.cmp(&right.path));
    disks
}

#[cfg(windows)]
fn same_drive(left: &std::path::Path, right: &std::path::Path) -> bool {
    use std::path::Component;
    match (left.components().next(), right.components().next()) {
        (Some(left @ Component::Prefix(_)), Some(right @ Component::Prefix(_))) => {
            crate::build_output::same_component(left, right)
        }
        _ => false,
    }
}

#[cfg(windows)]
fn safe_local_file(path: &std::path::Path) -> bool {
    use std::{
        fs,
        os::windows::fs::MetadataExt,
        path::{Component, Prefix},
    };
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT,
    };

    use crate::{Environment, SystemEnvironment, VolumeKind};

    // Reject UNC, device paths and parent traversal before any filesystem call.
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
        || !matches!(
            SystemEnvironment.volume_kind(path),
            VolumeKind::Fixed | VolumeKind::Removable
        )
    {
        return false;
    }

    let unsafe_attributes = FILE_ATTRIBUTE_REPARSE_POINT.0
        | FILE_ATTRIBUTE_OFFLINE.0
        | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;
    let ancestors: Vec<_> = path.ancestors().collect();
    for ancestor in ancestors.into_iter().rev() {
        let Ok(metadata) = fs::symlink_metadata(ancestor) else {
            return false;
        };
        if metadata.file_attributes() & unsafe_attributes != 0 {
            return false;
        }
        if ancestor == path {
            return metadata.is_file();
        }
        if !metadata.is_dir() {
            return false;
        }
    }
    false
}

#[cfg(windows)]
fn docker_data_folder(settings: &std::path::Path) -> Option<PathBuf> {
    use std::{
        io::Read,
        os::windows::fs::{MetadataExt, OpenOptionsExt},
    };
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    };

    if !safe_local_file(settings) {
        return None;
    }
    // Open the final entry without following a reparse point, and recheck the
    // opened handle before reading in case the entry changed after the check.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(settings)
        .ok()?;
    let metadata = file.metadata().ok()?;
    let unsafe_attributes = FILE_ATTRIBUTE_REPARSE_POINT.0
        | FILE_ATTRIBUTE_OFFLINE.0
        | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;
    if !metadata.is_file() || metadata.file_attributes() & unsafe_attributes != 0 {
        return None;
    }
    // Limit the amount read from an unexpected or damaged settings file.
    let mut bytes = Vec::new();
    file.take(1024 * 1024 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 1024 * 1024 {
        return None;
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let folder = value.get("DataFolder")?.as_str()?;
    let path = PathBuf::from(folder);
    path.is_absolute().then_some(path)
}

/// WSL registers each distribution under the current user's Lxss key.
#[cfg(windows)]
fn registered_distributions() -> Vec<(String, PathBuf, String)> {
    use windows::{
        Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey,
            RegEnumKeyW, RegGetValueW, RegOpenKeyExW,
        },
        core::{HSTRING, PCWSTR},
    };

    const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    fn string_value(key: HKEY, name: &str) -> Option<String> {
        let name = HSTRING::from(name);
        let mut data = vec![0u16; 32768];
        let mut bytes = (data.len() * 2) as u32;
        // SAFETY: the buffer and its length remain valid for the duration of the call.
        let result = unsafe {
            RegGetValueW(
                key,
                PCWSTR::null(),
                &name,
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                None,
                Some(data.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        if result.0 != 0 || bytes < 2 || bytes as usize > data.len() * 2 {
            return None;
        }
        let end = data
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(data.len());
        String::from_utf16(&data[..end]).ok()
    }

    let mut key = HKEY::default();
    // SAFETY: the key name and output handle are valid for this call.
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(LXSS),
            None,
            KEY_READ,
            &mut key,
        )
    }
    .0 != 0
    {
        return Vec::new();
    }
    let mut found = Vec::new();
    for index in 0.. {
        let mut name = [0u16; 256];
        // SAFETY: the buffer is large enough for a registry key name.
        if unsafe { RegEnumKeyW(key, index, Some(&mut name)) }.0 != 0 {
            break;
        }
        let end = name
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(name.len());
        let Ok(name) = String::from_utf16(&name[..end]) else {
            continue;
        };
        let mut child = HKEY::default();
        // SAFETY: the parent handle and UTF-16 key name are valid.
        if unsafe { RegOpenKeyExW(key, &HSTRING::from(name), None, KEY_READ, &mut child) }.0 != 0 {
            continue;
        }
        let distro = string_value(child, "DistributionName");
        let base = string_value(child, "BasePath");
        let filename = string_value(child, "VhdFileName")
            .filter(|name| {
                std::path::Path::new(name)
                    .file_name()
                    .is_some_and(|part| part == name.as_str())
            })
            .unwrap_or_else(|| "ext4.vhdx".into());
        if let (Some(distro), Some(base)) = (distro, base) {
            found.push((distro, PathBuf::from(base), filename));
        }
        // SAFETY: this handle was opened successfully above.
        let _ = unsafe { RegCloseKey(child) };
    }
    // SAFETY: this handle was opened successfully above.
    let _ = unsafe { RegCloseKey(key) };
    found
}

#[cfg(windows)]
fn allocated_bytes(path: &std::path::Path) -> Option<u64> {
    use std::{mem::size_of, os::windows::ffi::OsStrExt};
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            Storage::FileSystem::{
                CreateFileW, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
                FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_STANDARD_INFO, FileStandardInfo,
                GetFileInformationByHandleEx, OPEN_EXISTING,
            },
        },
        core::PCWSTR,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: open only the entry's attributes, without following a reparse point.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .ok()?;
    let mut info = FILE_STANDARD_INFO::default();
    // SAFETY: info points to a live FILE_STANDARD_INFO of the supplied size.
    let result = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileStandardInfo,
            (&mut info as *mut FILE_STANDARD_INFO).cast(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        )
    };
    // SAFETY: the handle was opened above.
    let _ = unsafe { CloseHandle(handle) };
    result.ok()?;
    u64::try_from(info.AllocationSize).ok()
}

#[cfg(all(test, windows))]
mod tests {
    use std::{fs, process::Command};

    use tempfile::TempDir;

    use super::{docker_data_folder, safe_local_file};

    #[test]
    fn settings_are_read_only_through_ordinary_local_directories() {
        let fixture = TempDir::new().unwrap();
        let directory = fixture.path().join("settings");
        fs::create_dir(&directory).unwrap();
        let settings = directory.join("settings-store.json");
        let data_folder = fixture.path().join("docker-data");
        let contents = serde_json::json!({ "DataFolder": data_folder }).to_string();
        fs::write(&settings, contents).unwrap();

        assert!(safe_local_file(&settings));
        assert_eq!(docker_data_folder(&settings), Some(data_folder));
        assert!(!safe_local_file(
            &directory.join("..").join("settings/settings-store.json")
        ));
        assert!(!safe_local_file(std::path::Path::new(
            r"\\server\share\settings-store.json"
        )));

        let junction = fixture.path().join("junction");
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&directory)
            .status()
            .unwrap();
        assert!(status.success());
        let through_junction = junction.join("settings-store.json");
        assert!(!safe_local_file(&through_junction));
        assert_eq!(docker_data_folder(&through_junction), None);
    }
}
