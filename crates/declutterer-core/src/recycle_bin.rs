//! Windows Recycle Bin access. There is deliberately no deletion fallback.

#[cfg(windows)]
use std::{io, path::Path};

#[cfg(windows)]
use crate::RecycleBinStatus;

/// Check the volume and the settings that can disable recycling for it.
#[cfg(windows)]
pub(crate) fn status(path: &Path) -> RecycleBinStatus {
    use std::{
        mem::size_of,
        path::{Component, Prefix},
    };
    use windows::{
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
            Storage::FileSystem::GetVolumeNameForVolumeMountPointW,
            System::Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW,
            },
            UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW},
        },
        core::HSTRING,
    };

    fn value(key: HKEY, subkey: &str, name: &str) -> Result<Option<u32>, String> {
        let mut data = 0u32;
        let mut bytes = size_of::<u32>() as u32;
        // SAFETY: the output buffer and its length are valid for this call.
        let result = unsafe {
            RegGetValueW(
                key,
                &HSTRING::from(subkey),
                &HSTRING::from(name),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut data as *mut u32).cast()),
                Some(&mut bytes),
            )
        };
        match result {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            result if result.0 == 0 => Ok(Some(data)),
            _ => Err("Windows could not read Recycle Bin settings".into()),
        }
    }

    let check = || -> Result<(), String> {
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return Err("The volume could not be identified".into());
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return Err("The volume has no local Recycle Bin".into());
        };
        let root = HSTRING::from(format!("{}:\\", char::from(letter)));
        let mut volume = [0u16; 64];
        // SAFETY: the output buffer is writable and root is NUL terminated.
        unsafe { GetVolumeNameForVolumeMountPointW(&root, &mut volume) }
            .map_err(|_| "Windows could not identify the volume".to_string())?;
        let end = volume
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(volume.len());
        let volume = String::from_utf16(&volume[..end])
            .map_err(|_| "Windows returned an invalid volume name".to_string())?;
        let guid = volume
            .find('{')
            .and_then(|start| {
                volume[start..]
                    .find('}')
                    .map(|end| &volume[start..=start + end])
            })
            .ok_or_else(|| "Windows returned an invalid volume name".to_string())?;
        const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
        const BUCKET: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket";
        for key in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            if value(key, POLICY, "NoRecycleFiles")?.is_some_and(|v| v != 0)
                || value(key, BUCKET, "NukeOnDelete")?.is_some_and(|v| v != 0)
            {
                return Err("The Recycle Bin is disabled by Windows settings or policy".into());
            }
        }
        let volume_key = format!(r"{BUCKET}\Volume\{guid}");
        if value(HKEY_CURRENT_USER, &volume_key, "NukeOnDelete")?.is_some_and(|v| v != 0)
            || value(HKEY_CURRENT_USER, &volume_key, "MaxCapacity")? == Some(0)
        {
            return Err("The Recycle Bin is disabled on this drive".into());
        }
        let mut info = SHQUERYRBINFO {
            cbSize: size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: info points to a correctly sized writable structure.
        unsafe { SHQueryRecycleBinW(&root, &mut info) }
            .map_err(|_| "Windows could not find a Recycle Bin for this drive".to_string())?;
        Ok(())
    };
    match check() {
        Ok(()) => RecycleBinStatus::Available,
        Err(reason) => RecycleBinStatus::Unavailable(reason),
    }
}

/// The pinned library uses the Windows recycle-only operation and reports
/// failures, including items too large for the bin.
#[cfg(windows)]
pub(crate) fn move_item(path: &Path) -> io::Result<()> {
    if let RecycleBinStatus::Unavailable(reason) = status(path) {
        return Err(io::Error::other(reason));
    }
    trash::delete(path).map_err(|error| io::Error::other(error.to_string()))
}
