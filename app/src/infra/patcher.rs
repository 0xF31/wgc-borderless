use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;

use wgc_shared::is_supported_windows_build;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    GetLastError, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, SYSTEMTIME,
};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows::Win32::System::SystemInformation::GetLocalTime;

use crate::infra::dwm::apply_hook;
use crate::infra::env::{install_dir, is_preview_mode, to_wide_null, DLL_NAME, EXE_NAME};
use crate::infra::symbols::prepare_hook_config;
use crate::infra::task::{register_startup_task, remove_startup_task};

static HOOK_DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/wgc_border_hook.dll"));

fn append_log(message: &str) {
    let Some(dir) = install_dir() else { return };
    let file_path = dir.join("app.log");
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(file_path) else {
        return;
    };
    let now: SYSTEMTIME = unsafe { GetLocalTime() };
    let _ = write!(
        file,
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] {message}\r\n",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    );
}

fn write_dll(dest: &Path, dll_bytes: &[u8]) -> Result<(), String> {
    let mut out = File::create(dest)
        .map_err(|_| "Previous DLL is in use. Restart Windows and retry.".to_string())?;
    out.write_all(dll_bytes)
        .and_then(|_| out.sync_all())
        .map_err(|_| "Previous DLL is in use. Restart Windows and retry.".to_string())
}

fn delete_or_schedule_file(path: &Path) -> bool {
    if fs::remove_file(path).is_ok() {
        return true;
    }
    let err = unsafe { GetLastError() };
    if err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND {
        return true;
    }
    let Some(s) = path.to_str() else { return false };
    let wide = to_wide_null(s);
    unsafe {
        MoveFileExW(
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
        .is_ok()
    }
}

fn remove_install_tree(path: &Path) -> bool {
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let child = entry.path();
            let ok = if child.is_dir() {
                remove_install_tree(&child)
            } else {
                delete_or_schedule_file(&child)
            };
            if !ok {
                return false;
            }
        }
    }
    if fs::remove_dir(path).is_ok() {
        return true;
    }
    let err = unsafe { GetLastError() };
    if err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND {
        return true;
    }
    let Some(s) = path.to_str() else { return false };
    let wide = to_wide_null(s);
    unsafe {
        MoveFileExW(
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
        .is_ok()
    }
}

fn install_core() -> Result<String, String> {
    if !is_supported_windows_build() {
        return Err("Unsupported Windows build.".to_string());
    }
    let dir = install_dir().ok_or_else(|| "Install path unavailable.".to_string())?;
    fs::create_dir_all(&dir).map_err(|_| "Could not create install folder.".to_string())?;

    let exe = dir.join(EXE_NAME);
    let dll = dir.join(DLL_NAME);
    let own = std::env::current_exe().map_err(|_| "Executable path unavailable.".to_string())?;
    let running_installed = own
        .to_string_lossy()
        .eq_ignore_ascii_case(&exe.to_string_lossy());

    if !running_installed || !dll.exists() {
        write_dll(&dll, HOOK_DLL)?;
    }
    if !running_installed {
        fs::copy(&own, &exe).map_err(|_| "Could not update the executable.".to_string())?;
    }

    let config = prepare_hook_config(&dir)?;
    apply_hook(&dll, &config)?;
    register_startup_task(&exe)?;
    Ok("Applied.".to_string())
}

fn background_core() -> Result<String, String> {
    if !is_supported_windows_build() {
        return Err("Unsupported Windows build.".to_string());
    }
    let dir = install_dir().ok_or_else(|| "Install path unavailable.".to_string())?;
    let dll = dir.join(DLL_NAME);
    if !dll.exists() {
        return Err("Installed DLL not found.".to_string());
    }
    let config = prepare_hook_config(&dir)?;
    apply_hook(&dll, &config)?;
    Ok("Applied.".to_string())
}

pub fn install() -> (bool, String) {
    if is_preview_mode() {
        return (false, "Preview mode is read-only.".to_string());
    }
    match install_core() {
        Ok(msg) => {
            append_log(&msg);
            (true, msg)
        }
        Err(msg) => {
            append_log(&msg);
            (false, msg)
        }
    }
}

pub fn background() -> (bool, String) {
    match background_core() {
        Ok(msg) => {
            append_log(&msg);
            (true, msg)
        }
        Err(msg) => {
            append_log(&msg);
            (false, msg)
        }
    }
}

pub fn uninstall() -> (bool, String) {
    if is_preview_mode() {
        return (false, "Preview mode is read-only.".to_string());
    }
    if let Err(msg) = remove_startup_task() {
        return (false, msg);
    }
    let Some(dir) = install_dir() else {
        return (false, "Install path unavailable.".to_string());
    };
    if !dir.exists() {
        return (true, "Removed.".to_string());
    }
    if !remove_install_tree(&dir) {
        return (false, "Startup disabled. File cleanup failed.".to_string());
    }
    (true, "Removed. Restart Windows to finish.".to_string())
}
