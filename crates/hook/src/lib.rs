#![cfg(all(target_os = "windows", target_arch = "x86_64"))]

use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::OnceLock;

use retour::RawDetour;
use wgc_shared::{
    in_image, is_supported_windows_build, read_pe_pdb_identity, HookConfig, HOOK_ALREADY_MODIFIED,
    HOOK_BUSY, HOOK_DETOUR_FAILED, HOOK_INVALID_ADDRESS, HOOK_OK, HOOK_UDWM_MISSING,
    HOOK_UNSUPPORTED_WINDOWS, HOOK_WRONG_UDWM_VERSION,
};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HMODULE, RECT, S_OK, TRUE};
use windows_sys::Win32::System::LibraryLoader::{DisableThreadLibraryCalls, GetModuleHandleW};
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

// 0 = idle, 1 = installing, 2 = installed
static HOOK_STATE: AtomicI32 = AtomicI32::new(0);

#[allow(dead_code)]
struct PersistentDetour(RawDetour);
unsafe impl Send for PersistentDetour {}
unsafe impl Sync for PersistentDetour {}

static ACTIVE_HOOK: OnceLock<PersistentDetour> = OnceLock::new();

unsafe extern "system" fn no_border(
    _this: *mut c_void,
    _rect: *const RECT,
    _flags: u32,
    _extra: *const c_void,
) -> i32 {
    S_OK
}

unsafe fn looks_hooked(address: *const u8) -> bool {
    let bytes = std::slice::from_raw_parts(address, 12);
    bytes[0] == 0xE9
        || bytes[0] == 0xEB
        || (bytes[0] == 0xFF && bytes[1] == 0x25)
        || (bytes[0] == 0x48 && bytes[1] == 0xB8 && bytes[10] == 0xFF && bytes[11] == 0xE0)
}

unsafe fn install_hook_inner(config: &HookConfig) -> u32 {
    if !is_supported_windows_build() {
        return HOOK_UNSUPPORTED_WINDOWS;
    }

    let udwm_name: Vec<u16> = "uDWM.dll\0".encode_utf16().collect();
    let udwm = GetModuleHandleW(udwm_name.as_ptr());
    if udwm.is_null() {
        return HOOK_UDWM_MISSING;
    }

    let Some((live_index, image_size)) = read_pe_pdb_identity(udwm) else {
        return HOOK_WRONG_UDWM_VERSION;
    };
    let Some(expected_index) = config.pdb_index_str() else {
        return HOOK_WRONG_UDWM_VERSION;
    };
    if !live_index.eq_ignore_ascii_case(&expected_index) {
        return HOOK_WRONG_UDWM_VERSION;
    }

    let rva = config.function_rva as usize;
    if rva == 0 || !in_image(rva, 12, image_size) {
        return HOOK_INVALID_ADDRESS;
    }

    let target = (udwm as *const u8).add(rva);
    if looks_hooked(target) {
        return HOOK_ALREADY_MODIFIED;
    }

    let Ok(detour) = RawDetour::new(target as *const (), no_border as *const ()) else {
        return HOOK_DETOUR_FAILED;
    };
    if detour.enable().is_err() {
        return HOOK_DETOUR_FAILED;
    }

    let _ = ACTIVE_HOOK.set(PersistentDetour(detour));
    HOOK_OK
}

#[no_mangle]
pub unsafe extern "system" fn WgcStartHook(parameter: *mut c_void) -> u32 {
    if parameter.is_null() {
        return HOOK_INVALID_ADDRESS;
    }

    match HOOK_STATE.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => {}
        Err(2) => return HOOK_OK,
        Err(_) => return HOOK_BUSY,
    }

    let config = &*(parameter as *const HookConfig);
    let result = install_hook_inner(config);
    HOOK_STATE.store(if result == HOOK_OK { 2 } else { 0 }, Ordering::Release);
    result
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(
    instance: HMODULE,
    reason: u32,
    _reserved: *mut c_void,
) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        DisableThreadLibraryCalls(instance);
    }
    TRUE
}
