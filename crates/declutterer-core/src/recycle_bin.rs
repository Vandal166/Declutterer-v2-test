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

#[cfg(all(test, windows))]
mod tests {
    use super::move_item;
    use std::{fs, path::Path};
    use tempfile::TempDir;

    fn disposable_machine() {
        assert_eq!(
            std::env::var("DECLUTTERER_DISPOSABLE_VM").as_deref(),
            Ok("1"),
            "Run real Recycle Bin tests only in a disposable Windows VM"
        );
    }

    fn assert_in_real_bin(original: &Path) {
        let parent = fs::canonicalize(original.parent().unwrap()).unwrap();
        let name = original.file_name().unwrap();
        assert!(
            trash::os_limited::list().unwrap().iter().any(|item| {
                item.name == name
                    && fs::canonicalize(&item.original_parent).is_ok_and(|path| path == parent)
            }),
            "The fixture was not found in the Recycle Bin"
        );
    }

    #[test]
    #[ignore = "Uses the real Recycle Bin; run only in a disposable Windows VM"]
    fn moves_a_file_to_the_real_bin() {
        disposable_machine();
        let fixture = TempDir::new().unwrap();
        let file = fixture.path().join("output.txt");
        fs::write(&file, b"fixture").unwrap();
        move_item(&file).unwrap();
        assert!(!file.exists());
        assert_in_real_bin(&file);
    }

    #[test]
    #[ignore = "Uses the real Recycle Bin; run only in a disposable Windows VM"]
    fn moves_a_folder_to_the_real_bin() {
        disposable_machine();
        let fixture = TempDir::new().unwrap();
        let folder = fixture.path().join("target");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("output"), b"fixture").unwrap();
        move_item(&folder).unwrap();
        assert!(!folder.exists());
        assert_in_real_bin(&folder);
    }
}
