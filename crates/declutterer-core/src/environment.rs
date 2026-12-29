use std::path::Path;

/// What the core needs to know about the machine. Tests supply their own.
pub trait Environment {
    /// The kind of volume an absolute path is on. Must not touch the network.
    fn volume_kind(&self, path: &Path) -> VolumeKind;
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
}

/// v1 is Windows-only. This lets the core build and be tested elsewhere,
/// where network volumes are not detected.
#[cfg(not(windows))]
impl Environment for SystemEnvironment {
    fn volume_kind(&self, _path: &Path) -> VolumeKind {
        VolumeKind::Fixed
    }
}
