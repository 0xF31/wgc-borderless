use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use wgc_shared::{is_supported_windows_build_values, query_windows_version};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HINSTANCE};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[cfg(debug_assertions)]
use crate::domain::state::NoticeKind;
use crate::domain::state::{ActionNotice, SystemSnapshot};
use crate::infra::task::is_startup_task_registered;

// Keep the install directory stable so existing installations can be removed.
pub const FOLDER_NAME: &str = "WgcBorderlessWin10";
pub const EXE_NAME: &str = "wgc-borderless.exe";
pub const DLL_NAME: &str = "wgc_border_hook.dll";
pub const AUTHOR_URL: &str = "https://github.com/zckfw";

pub fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn wide_slice_to_string(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end])
}

pub fn install_dir() -> Option<PathBuf> {
    unsafe {
        let raw: PWSTR =
            SHGetKnownFolderPath(&FOLDERID_ProgramFiles, Default::default(), None).ok()?;
        let base = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        base.map(|b| PathBuf::from(b).join(FOLDER_NAME))
    }
}

pub fn system_directory() -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            size,
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

pub fn is_dll_pending_delete() -> bool {
    let subkey = to_wide_null("SYSTEM\\CurrentControlSet\\Control\\Session Manager");
    let value = to_wide_null("PendingFileRenameOperations");
    let mut bytes: u32 = 0;

    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_MULTI_SZ,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if status.0 != 0 || (bytes as usize) < std::mem::size_of::<u16>() * 2 {
        return false;
    }

    let mut buffer = vec![0u16; (bytes as usize / 2) + 2];
    let mut actual_bytes = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_MULTI_SZ,
            None,
            Some(buffer.as_mut_ptr() as *mut _),
            Some(&mut actual_bytes),
        )
    };
    if status.0 != 0 {
        return false;
    }

    let suffix = format!("{FOLDER_NAME}\\{DLL_NAME}").to_ascii_lowercase();
    let len = (actual_bytes as usize) / 2;
    let mut pos = 0usize;
    while pos < len && buffer[pos] != 0 {
        let src_end = buffer[pos..len]
            .iter()
            .position(|&c| c == 0)
            .map(|p| pos + p)
            .unwrap_or(len);
        let src = String::from_utf16_lossy(&buffer[pos..src_end]);
        pos = (src_end + 1).min(len);

        let dst = if pos < len {
            let dst_end = buffer[pos..len]
                .iter()
                .position(|&c| c == 0)
                .map(|p| pos + p)
                .unwrap_or(len);
            let s = String::from_utf16_lossy(&buffer[pos..dst_end]);
            pos = (dst_end + 1).min(len);
            s
        } else {
            String::new()
        };

        if dst.is_empty() && src.to_ascii_lowercase().ends_with(&suffix) {
            return true;
        }
    }
    false
}

pub fn open_author_url() -> bool {
    let verb = to_wide_null("open");
    let url = to_wide_null(AUTHOR_URL);
    let res: HINSTANCE = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(url.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    (res.0 as isize) > 32
}

#[cfg(debug_assertions)]
pub fn is_preview_mode() -> bool {
    matches!(
        std::env::var("WGC_UI_PREVIEW_STATE").ok().as_deref(),
        Some("absent" | "installed" | "incompatible" | "no_admin" | "error")
    )
}

#[cfg(not(debug_assertions))]
pub fn is_preview_mode() -> bool {
    false
}

#[cfg(debug_assertions)]
pub fn preview_initial_notice() -> Option<ActionNotice> {
    match std::env::var("WGC_UI_PREVIEW_STATE").ok().as_deref() {
        Some("error") => Some(ActionNotice {
            kind: NoticeKind::Error,
            message: "Previous DLL is in use. Restart Windows and retry.".to_string(),
        }),
        _ => None,
    }
}

#[cfg(not(debug_assertions))]
pub fn preview_initial_notice() -> Option<ActionNotice> {
    None
}

#[cfg(debug_assertions)]
fn preview_snapshot() -> Option<SystemSnapshot> {
    match std::env::var("WGC_UI_PREVIEW_STATE").ok().as_deref() {
        Some("absent" | "error") => Some(SystemSnapshot {
            windows_major: 10,
            windows_build: 19045,
            compatible: true,
            task_registered: false,
            exe_exists: false,
            dll_exists: false,
            dll_pending_delete: false,
            elevated: true,
        }),
        Some("installed") => Some(SystemSnapshot {
            windows_major: 10,
            windows_build: 19045,
            compatible: true,
            task_registered: true,
            exe_exists: true,
            dll_exists: true,
            dll_pending_delete: false,
            elevated: true,
        }),
        Some("incompatible") => Some(SystemSnapshot {
            windows_major: 10,
            windows_build: 22631,
            compatible: false,
            task_registered: false,
            exe_exists: false,
            dll_exists: false,
            dll_pending_delete: false,
            elevated: true,
        }),
        Some("no_admin") => Some(SystemSnapshot {
            windows_major: 10,
            windows_build: 19045,
            compatible: true,
            task_registered: false,
            exe_exists: false,
            dll_exists: false,
            dll_pending_delete: false,
            elevated: false,
        }),
        _ => None,
    }
}

pub fn query_snapshot() -> SystemSnapshot {
    #[cfg(debug_assertions)]
    if let Some(snap) = preview_snapshot() {
        return snap;
    }

    let (windows_major, windows_build) = query_windows_version().unwrap_or((0, 0));
    let compatible = is_supported_windows_build_values(windows_major, windows_build);
    let (exe_exists, dll_exists) = match install_dir() {
        Some(dir) => (dir.join(EXE_NAME).is_file(), dir.join(DLL_NAME).is_file()),
        None => (false, false),
    };

    SystemSnapshot {
        windows_major,
        windows_build,
        compatible,
        task_registered: is_startup_task_registered(),
        exe_exists,
        dll_exists,
        dll_pending_delete: is_dll_pending_delete(),
        elevated: is_elevated(),
    }
}
