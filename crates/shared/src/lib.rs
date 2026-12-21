#![cfg(all(target_os = "windows", target_arch = "x86_64"))]

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::Diagnostics::Debug::{
    IMAGE_DEBUG_DIRECTORY, IMAGE_DEBUG_TYPE_CODEVIEW, IMAGE_DIRECTORY_ENTRY_DEBUG,
    IMAGE_NT_HEADERS64, IMAGE_NT_OPTIONAL_HDR64_MAGIC,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOEXW;
use windows_sys::Win32::System::SystemServices::{
    IMAGE_DOS_HEADER, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE,
};

pub const PDB_INDEX_CAP: usize = 64;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HookConfig {
    pub function_rva: u32,
    pub pdb_index: [u16; PDB_INDEX_CAP],
}

impl Default for HookConfig {
    fn default() -> Self {
        Self {
            function_rva: 0,
            pdb_index: [0u16; PDB_INDEX_CAP],
        }
    }
}

impl HookConfig {
    pub fn from_rva_and_index(function_rva: u32, index: &str) -> Option<Self> {
        let units: Vec<u16> = index.encode_utf16().collect();
        if units.is_empty() || units.len() >= PDB_INDEX_CAP {
            return None;
        }
        let mut cfg = Self {
            function_rva,
            pdb_index: [0u16; PDB_INDEX_CAP],
        };
        cfg.pdb_index[..units.len()].copy_from_slice(&units);
        Some(cfg)
    }

    pub fn pdb_index_str(&self) -> Option<String> {
        let nul = self.pdb_index.iter().position(|&c| c == 0)?;
        String::from_utf16(&self.pdb_index[..nul]).ok()
    }
}

// Return codes from WgcStartHook, called through CreateRemoteThread.
pub const HOOK_OK: u32 = 0;
pub const HOOK_UNSUPPORTED_WINDOWS: u32 = 1;
pub const HOOK_UDWM_MISSING: u32 = 2;
pub const HOOK_WRONG_UDWM_VERSION: u32 = 3;
pub const HOOK_INVALID_ADDRESS: u32 = 4;
pub const HOOK_ALREADY_MODIFIED: u32 = 5;
pub const HOOK_DETOUR_FAILED: u32 = 6;
pub const HOOK_BUSY: u32 = 7;

pub fn in_image(offset: usize, length: usize, image_size: usize) -> bool {
    offset <= image_size && length <= image_size - offset
}

pub fn query_windows_version() -> Option<(u32, u32)> {
    type RtlGetVersionFn = unsafe extern "system" fn(*mut OSVERSIONINFOEXW) -> i32;
    let ntdll_name: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
    unsafe {
        let ntdll = GetModuleHandleW(ntdll_name.as_ptr());
        if ntdll.is_null() {
            return None;
        }
        let proc = GetProcAddress(ntdll, b"RtlGetVersion\0".as_ptr())?;
        let rtl_get_version: RtlGetVersionFn = std::mem::transmute(proc);
        let mut info: OSVERSIONINFOEXW = std::mem::zeroed();
        info.dwOSVersionInfoSize = size_of::<OSVERSIONINFOEXW>() as u32;
        if rtl_get_version(&mut info) == 0 {
            Some((info.dwMajorVersion, info.dwBuildNumber))
        } else {
            None
        }
    }
}

pub fn is_supported_windows_build_values(major: u32, build: u32) -> bool {
    major == 10 && (build == 19044 || build == 19045)
}

pub fn is_supported_windows_build() -> bool {
    query_windows_version()
        .map(|(major, build)| is_supported_windows_build_values(major, build))
        .unwrap_or(false)
}

/// Format an RSDS (CodeView) GUID + age into the Microsoft symbol server index string.
pub fn format_rsds_index(rsds: &[u8]) -> Option<String> {
    if rsds.len() < 24 || &rsds[..4] != b"RSDS" {
        return None;
    }
    let data1 = u32::from_le_bytes(rsds[4..8].try_into().ok()?);
    let data2 = u16::from_le_bytes(rsds[8..10].try_into().ok()?);
    let data3 = u16::from_le_bytes(rsds[10..12].try_into().ok()?);
    let d4 = &rsds[12..20];
    let age = u32::from_le_bytes(rsds[20..24].try_into().ok()?);
    Some(format!(
        "{data1:08X}{data2:04X}{data3:04X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}{age:X}",
        d4[0], d4[1], d4[2], d4[3], d4[4], d4[5], d4[6], d4[7]
    ))
}

/// Read the RSDS PDB index and SizeOfImage from a PE64 module mapped with section layout.
///
/// # Safety
/// `module` must be a valid mapped PE64 image handle.
pub unsafe fn read_pe_pdb_identity(module: HMODULE) -> Option<(String, usize)> {
    if module == null_mut::<c_void>() {
        return None;
    }
    let base = module as *const u8;
    let dos = &*(base as *const IMAGE_DOS_HEADER);
    if dos.e_magic != IMAGE_DOS_SIGNATURE || dos.e_lfanew <= 0 || dos.e_lfanew > 4096 {
        return None;
    }
    let nt = &*(base.add(dos.e_lfanew as usize) as *const IMAGE_NT_HEADERS64);
    if nt.Signature != IMAGE_NT_SIGNATURE
        || nt.OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC
    {
        return None;
    }
    let image_size = nt.OptionalHeader.SizeOfImage as usize;
    let dir = nt.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_DEBUG as usize];
    let dir_va = dir.VirtualAddress as usize;
    let dir_size = dir.Size as usize;
    if !in_image(dir_va, dir_size, image_size) || dir_size < size_of::<IMAGE_DEBUG_DIRECTORY>() {
        return None;
    }
    let count = dir_size / size_of::<IMAGE_DEBUG_DIRECTORY>();
    let entries = base.add(dir_va) as *const IMAGE_DEBUG_DIRECTORY;
    for i in 0..count {
        let entry = &*entries.add(i);
        if entry.Type != IMAGE_DEBUG_TYPE_CODEVIEW || (entry.SizeOfData as usize) < 24 {
            continue;
        }
        let data_rva = entry.AddressOfRawData as usize;
        if !in_image(data_rva, entry.SizeOfData as usize, image_size) {
            continue;
        }
        let slice = std::slice::from_raw_parts(base.add(data_rva), entry.SizeOfData as usize);
        if let Some(index) = format_rsds_index(slice) {
            return Some((index, image_size));
        }
    }
    None
}
