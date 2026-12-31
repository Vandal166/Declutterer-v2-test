use std::{io, path::PathBuf};

use crate::ScanPlan;

const RESCAN_ARGUMENT: &str = "--administrator-rescan";

/// Whether Windows can elevate this process under its current user account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElevationAvailability {
    SameAccount,
    DifferentAccount,
    Unavailable,
    AlreadyElevated,
}

/// Checks whether an administrator restart can keep the current account.
/// Failure to inspect the token makes elevation unavailable.
pub fn administrator_elevation_availability() -> ElevationAvailability {
    #[cfg(windows)]
    return windows_elevation::availability();
    #[cfg(not(windows))]
    ElevationAvailability::Unavailable
}

/// Requests a new application instance after an explicit user action.
/// The new instance receives only the exact root and the current account ID.
pub fn request_administrator_rescan(plan: &ScanPlan) -> io::Result<()> {
    #[cfg(windows)]
    return windows_elevation::request(plan);
    #[cfg(not(windows))]
    {
        let _ = plan;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Administrator restart is unavailable",
        ))
    }
}

/// Reads a restart request at application startup. A request is accepted only
/// by an elevated process belonging to the account that requested it.
pub fn administrator_rescan_root() -> io::Result<Option<PathBuf>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(RESCAN_ARGUMENT)) {
        return Ok(None);
    }
    let (Some(account), Some(root), None) = (args.next(), args.next(), args.next()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid administrator restart request",
        ));
    };
    if root.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Missing scan root",
        ));
    }
    #[cfg(windows)]
    windows_elevation::verify_restart(&account)?;
    #[cfg(not(windows))]
    {
        let _ = account;
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Administrator restart is unavailable",
        ));
    }
    #[cfg(windows)]
    Ok(Some(PathBuf::from(root)))
}

#[cfg(windows)]
mod windows_elevation {
    use std::{
        ffi::{OsStr, c_void},
        io,
        mem::{size_of, size_of_val},
        os::windows::ffi::OsStrExt,
        slice,
    };

    use windows::{
        Win32::{
            Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE},
            Security::{
                GetLengthSid, GetTokenInformation, IsValidSid, TOKEN_ELEVATION,
                TOKEN_ELEVATION_TYPE, TOKEN_LINKED_TOKEN, TOKEN_QUERY, TOKEN_USER, TokenElevation,
                TokenElevationType, TokenElevationTypeLimited, TokenLinkedToken, TokenUser,
            },
            System::Threading::{GetCurrentProcess, OpenProcessToken},
            UI::Shell::{
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
        },
        core::{HRESULT, PCWSTR},
    };

    use super::{ElevationAvailability, RESCAN_ARGUMENT};
    use crate::ScanPlan;

    struct Token(HANDLE);

    impl Drop for Token {
        fn drop(&mut self) {
            // SAFETY: this wrapper owns the token handle.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn current_token() -> Option<Token> {
        let mut handle = HANDLE::default();
        // SAFETY: the process pseudo-handle is valid and the output is writable.
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle).ok()?;
        }
        Some(Token(handle))
    }

    // Used only with fixed-size, plain Windows token information structures.
    fn token_value<T: Default>(
        token: &Token,
        class: windows::Win32::Security::TOKEN_INFORMATION_CLASS,
    ) -> Option<T> {
        let mut value = T::default();
        let mut length = 0;
        // SAFETY: the caller supplies the structure corresponding to the class,
        // and the buffer and length remain valid for the duration of the call.
        unsafe {
            GetTokenInformation(
                token.0,
                class,
                Some((&mut value as *mut T).cast::<c_void>()),
                size_of_val(&value) as u32,
                &mut length,
            )
            .ok()?;
        }
        Some(value)
    }

    fn is_elevated(token: &Token) -> Option<bool> {
        let elevation: TOKEN_ELEVATION = token_value(token, TokenElevation)?;
        Some(elevation.TokenIsElevated != 0)
    }

    /// Hex-encoded SID bytes identify the account across the two processes.
    fn account_id(token: &Token) -> Option<String> {
        let mut length = 0;
        // SAFETY: this first call requests the required buffer size.
        unsafe {
            let _ = GetTokenInformation(token.0, TokenUser, None, 0, &mut length);
        }
        if (length as usize) < size_of::<TOKEN_USER>() {
            return None;
        }
        // A word buffer provides alignment for TOKEN_USER and its SID.
        let mut buffer = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
        // SAFETY: the buffer is aligned and at least `length` bytes long.
        unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                Some(buffer.as_mut_ptr().cast()),
                length,
                &mut length,
            )
            .ok()?;
            let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
            let sid = user.User.Sid;
            if !IsValidSid(sid).as_bool() {
                return None;
            }
            let bytes = slice::from_raw_parts(sid.0.cast::<u8>(), GetLengthSid(sid) as usize);
            Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
        }
    }

    fn inspect() -> Option<ElevationAvailability> {
        let token = current_token()?;
        if is_elevated(&token)? {
            return Some(ElevationAvailability::AlreadyElevated);
        }
        let kind: TOKEN_ELEVATION_TYPE = token_value(&token, TokenElevationType)?;
        if kind != TokenElevationTypeLimited {
            return Some(ElevationAvailability::Unavailable);
        }
        let linked: TOKEN_LINKED_TOKEN = token_value(&token, TokenLinkedToken)?;
        let linked = Token(linked.LinkedToken);
        if !is_elevated(&linked)? {
            return Some(ElevationAvailability::Unavailable);
        }
        Some(if account_id(&token)? == account_id(&linked)? {
            ElevationAvailability::SameAccount
        } else {
            ElevationAvailability::DifferentAccount
        })
    }

    pub(super) fn availability() -> ElevationAvailability {
        inspect().unwrap_or(ElevationAvailability::Unavailable)
    }

    fn wide_nul(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain(Some(0)).collect()
    }

    // Quote a single argument according to Windows command-line parsing rules.
    fn quote_argument(value: &OsStr, output: &mut Vec<u16>) {
        const SLASH: u16 = b'\\' as u16;
        const QUOTE: u16 = b'"' as u16;
        output.push(QUOTE);
        let mut slashes = 0;
        for unit in value.encode_wide() {
            if unit == SLASH {
                slashes += 1;
            } else {
                output.extend(std::iter::repeat_n(
                    SLASH,
                    if unit == QUOTE {
                        slashes * 2 + 1
                    } else {
                        slashes
                    },
                ));
                output.push(unit);
                slashes = 0;
            }
        }
        output.extend(std::iter::repeat_n(SLASH, slashes * 2));
        output.push(QUOTE);
    }

    pub(super) fn request(plan: &ScanPlan) -> io::Result<()> {
        if availability() != ElevationAvailability::SameAccount {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Administrator restart under the same account is unavailable",
            ));
        }
        let account = current_token()
            .and_then(|token| account_id(&token))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Could not verify the current account",
                )
            })?;
        let executable = std::env::current_exe()?;
        let executable = wide_nul(executable.as_os_str());
        let verb = wide_nul(OsStr::new("runas"));
        let mut parameters = Vec::new();
        quote_argument(OsStr::new(RESCAN_ARGUMENT), &mut parameters);
        parameters.push(b' ' as u16);
        quote_argument(OsStr::new(&account), &mut parameters);
        parameters.push(b' ' as u16);
        quote_argument(plan.root.as_os_str(), &mut parameters);
        parameters.push(0);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(executable.as_ptr()),
            lpParameters: PCWSTR(parameters.as_ptr()),
            nShow: 1,
            ..Default::default()
        };
        // SAFETY: all string buffers and the structure live through the call.
        // The runas verb asks Windows to display the UAC consent prompt.
        unsafe { ShellExecuteExW(&mut info) }.map_err(|error| {
            if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Administrator restart was cancelled",
                )
            } else {
                io::Error::other(error)
            }
        })
    }

    pub(super) fn verify_restart(expected: &OsStr) -> io::Result<()> {
        let verified = current_token()
            .and_then(|token| {
                if !is_elevated(&token)? {
                    return Some(false);
                }
                Some(OsStr::new(&account_id(&token)?) == expected)
            })
            .unwrap_or(false);
        if verified {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Administrator restart requires elevation under the same account",
            ))
        }
    }
}
