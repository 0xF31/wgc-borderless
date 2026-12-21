use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use std::thread;
use std::time::Duration;

use wgc_shared::{
    HookConfig, HOOK_ALREADY_MODIFIED, HOOK_BUSY, HOOK_DETOUR_FAILED, HOOK_INVALID_ADDRESS,
    HOOK_OK, HOOK_UDWM_MISSING, HOOK_UNSUPPORTED_WINDOWS, HOOK_WRONG_UDWM_VERSION,
};
use windows::core::{PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, FreeLibrary, GetLastError, ERROR_SUCCESS, HANDLE, HMODULE, LUID, WAIT_OBJECT_0,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, SE_DEBUG_NAME, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
    MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GetModuleHandleW, GetProcAddress, LoadLibraryExW,
    DONT_RESOLVE_DLL_REFERENCES, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{
    CreateRemoteThread, GetCurrentProcess, GetExitCodeThread, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_CREATE_THREAD, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_WRITE,
};

use crate::infra::env::{system_directory, to_wide_null, wide_slice_to_string};

fn hook_error_text(code: u32) -> &'static str {
    match code {
        HOOK_UNSUPPORTED_WINDOWS => "unsupported Windows build",
        HOOK_UDWM_MISSING => "uDWM.dll is not loaded",
        HOOK_WRONG_UDWM_VERSION => "Windows version changed",
        HOOK_INVALID_ADDRESS => "invalid symbol address",
        HOOK_ALREADY_MODIFIED => "another hook is active",
        HOOK_DETOUR_FAILED => "hook failed",
        HOOK_BUSY => "hook already in progress",
        _ => "unknown error",
    }
}

fn base_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn enable_debug_privilege() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .is_err()
        {
            return false;
        }
        let mut luid = LUID::default();
        let mut ok = false;
        if LookupPrivilegeValueW(PCWSTR::null(), SE_DEBUG_NAME, &mut luid).is_ok() {
            let mut privileges = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                ..Default::default()
            };
            privileges.Privileges[0].Luid = luid;
            privileges.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            if AdjustTokenPrivileges(token, false, Some(&privileges), 0, None, None).is_ok()
                && GetLastError() == ERROR_SUCCESS
            {
                ok = true;
            }
        }
        let _ = CloseHandle(token);
        ok
    }
}

fn is_system_dwm(process: HANDLE) -> bool {
    let Some(sys_dir) = system_directory() else {
        return false;
    };
    let expected = sys_dir.join("dwm.exe");
    let mut path_buf = [0u16; 260];
    let mut len = path_buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(path_buf.as_mut_ptr()),
            &mut len,
        )
    };
    if ok.is_err() {
        return false;
    }
    let actual = String::from_utf16_lossy(&path_buf[..len as usize]);
    actual.eq_ignore_ascii_case(&expected.to_string_lossy())
}

fn remote_load_library(pid: u32) -> Option<usize> {
    unsafe {
        let kernel_name = to_wide_null("kernel32.dll");
        let kernel = GetModuleHandleW(PCWSTR(kernel_name.as_ptr())).ok()?;
        let local = GetProcAddress(kernel, PCSTR(b"LoadLibraryW\0".as_ptr()))? as usize;

        let mut owner = HMODULE::default();
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(local as *const u16),
            &mut owner,
        )
        .ok()?;

        let mut owner_path = [0u16; 260];
        let owner_len = GetModuleFileNameW(Some(owner), &mut owner_path) as usize;
        if owner_len == 0 {
            return None;
        }
        let owner_str = String::from_utf16_lossy(&owner_path[..owner_len]);
        let owner_base_name = base_name(&owner_str);
        let offset = local.checked_sub(owner.0 as usize)?;

        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid).ok()?;
        let mut entry = MODULEENTRY32W {
            dwSize: size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        if Module32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let mod_name = wide_slice_to_string(&entry.szModule);
                if mod_name.eq_ignore_ascii_case(owner_base_name)
                    && offset < entry.modBaseSize as usize
                {
                    found = Some(entry.modBaseAddr as usize + offset);
                    break;
                }
                if Module32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

fn remote_module_base(pid: u32, dll_path: &str) -> Option<usize> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid).ok()?;
        let mut entry = MODULEENTRY32W {
            dwSize: size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        let mut base = None;
        if Module32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let exe_path = wide_slice_to_string(&entry.szExePath);
                if exe_path.eq_ignore_ascii_case(dll_path) {
                    base = Some(entry.modBaseAddr as usize);
                    break;
                }
                if Module32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        base
    }
}

fn start_hook_rva(dll_path: &str) -> Option<usize> {
    let wide = to_wide_null(dll_path);
    unsafe {
        let local = LoadLibraryExW(PCWSTR(wide.as_ptr()), None, DONT_RESOLVE_DLL_REFERENCES).ok()?;
        let entry = GetProcAddress(local, PCSTR(b"WgcStartHook\0".as_ptr())).map(|f| f as usize);
        let rva = entry.and_then(|addr| addr.checked_sub(local.0 as usize));
        let _ = FreeLibrary(local);
        rva
    }
}

fn load_remote_dll(process: HANDLE, pid: u32, dll_path: &str) -> Result<usize, String> {
    if let Some(base) = remote_module_base(pid, dll_path) {
        return Ok(base);
    }
    let start_addr =
        remote_load_library(pid).ok_or_else(|| "Could not locate LoadLibraryW.".to_string())?;
    let wide = to_wide_null(dll_path);
    let bytes = wide.len() * size_of::<u16>();

    unsafe {
        let remote_path = VirtualAllocEx(
            process,
            None,
            bytes,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        );
        if remote_path.is_null() {
            return Err("Could not allocate DWM memory.".to_string());
        }
        if WriteProcessMemory(process, remote_path, wide.as_ptr() as *const c_void, bytes, None)
            .is_err()
        {
            let _ = VirtualFreeEx(process, remote_path, 0, MEM_RELEASE);
            return Err("Could not pass the DLL path.".to_string());
        }
        let start_fn: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(start_addr);
        let thread = CreateRemoteThread(
            process,
            None,
            0,
            Some(start_fn),
            Some(remote_path),
            0,
            None,
        )
        .map_err(|_| {
            let _ = VirtualFreeEx(process, remote_path, 0, MEM_RELEASE);
            "Could not load the DLL into DWM.".to_string()
        })?;
        let wait = WaitForSingleObject(thread, 20_000);
        let _ = CloseHandle(thread);
        if wait != WAIT_OBJECT_0 {
            return Err("DLL load timed out.".to_string());
        }
        let _ = VirtualFreeEx(process, remote_path, 0, MEM_RELEASE);
    }

    remote_module_base(pid, dll_path).ok_or_else(|| "DLL did not load.".to_string())
}

fn start_remote_hook(
    process: HANDLE,
    base: usize,
    start_rva: usize,
    config: &HookConfig,
) -> Result<(), String> {
    let bytes = size_of::<HookConfig>();
    unsafe {
        let remote_cfg = VirtualAllocEx(
            process,
            None,
            bytes,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        );
        if remote_cfg.is_null() {
            return Err("Could not pass hook parameters.".to_string());
        }
        if WriteProcessMemory(
            process,
            remote_cfg,
            config as *const HookConfig as *const c_void,
            bytes,
            None,
        )
        .is_err()
        {
            let _ = VirtualFreeEx(process, remote_cfg, 0, MEM_RELEASE);
            return Err("Could not pass hook parameters.".to_string());
        }

        let remote_start: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(base + start_rva);
        let thread = CreateRemoteThread(
            process,
            None,
            0,
            Some(remote_start),
            Some(remote_cfg),
            0,
            None,
        )
        .map_err(|_| {
            let _ = VirtualFreeEx(process, remote_cfg, 0, MEM_RELEASE);
            "Could not start the hook.".to_string()
        })?;

        let wait = WaitForSingleObject(thread, 30_000);
        let mut code: u32 = u32::MAX;
        if wait == WAIT_OBJECT_0 {
            let _ = GetExitCodeThread(thread, &mut code);
            let _ = VirtualFreeEx(process, remote_cfg, 0, MEM_RELEASE);
        }
        let _ = CloseHandle(thread);

        if wait != WAIT_OBJECT_0 {
            return Err("Hook response timed out.".to_string());
        }
        if code != HOOK_OK {
            return Err(format!("Hook failed: {} ({code}).", hook_error_text(code)));
        }
    }
    Ok(())
}

fn inject_dwm(
    pid: u32,
    dll_path: &str,
    start_rva: usize,
    config: &HookConfig,
) -> Result<(), String> {
    let process = unsafe {
        OpenProcess(
            PROCESS_CREATE_THREAD
                | PROCESS_QUERY_LIMITED_INFORMATION
                | PROCESS_VM_OPERATION
                | PROCESS_VM_WRITE,
            false,
            pid,
        )
        .map_err(|_| format!("Could not open dwm.exe (PID {pid})."))?
    };

    let result = if !is_system_dwm(process) {
        Err("Unexpected dwm.exe process.".to_string())
    } else {
        load_remote_dll(process, pid, dll_path)
            .and_then(|base| start_remote_hook(process, base, start_rva, config))
    };

    unsafe {
        let _ = CloseHandle(process);
    }
    result
}

pub fn apply_hook(dll_path: &Path, config: &HookConfig) -> Result<(), String> {
    if !enable_debug_privilege() {
        return Err("Debug privilege unavailable.".to_string());
    }
    let dll_str = dll_path
        .to_str()
        .ok_or_else(|| "Invalid DLL path.".to_string())?;
    let start_rva = start_hook_rva(dll_str)
        .ok_or_else(|| "Installed DLL is outdated. Restart Windows and retry.".to_string())?;

    for attempt in 0..15 {
        let snapshot = unsafe {
            CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
                .map_err(|_| "Could not list processes.".to_string())?
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = 0usize;
        let mut success = 0usize;
        let mut last_error = String::new();

        unsafe {
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let exe = wide_slice_to_string(&entry.szExeFile);
                    if exe.eq_ignore_ascii_case("dwm.exe") {
                        found += 1;
                        match inject_dwm(entry.th32ProcessID, dll_str, start_rva, config) {
                            Ok(()) => success += 1,
                            Err(err) => last_error = err,
                        }
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
        }

        if found > 0 {
            return if success == found {
                Ok(())
            } else {
                Err(if last_error.is_empty() {
                    "Hook failed.".to_string()
                } else {
                    last_error
                })
            };
        }
        if attempt != 14 {
            thread::sleep(Duration::from_secs(2));
        }
    }
    Err("dwm.exe not found.".to_string())
}
