use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use pdb::{FallibleIterator, SymbolData, PDB};
use wgc_shared::{read_pe_pdb_identity, HookConfig};
use windows::core::PCWSTR;
use windows::Win32::Foundation::FreeLibrary;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::System::LibraryLoader::{LoadLibraryExW, DONT_RESOLVE_DLL_REFERENCES};

use crate::infra::env::{system_directory, to_wide_null};

const MAX_PDB_BYTES: u64 = 256 * 1024 * 1024;
const TARGET_CLASS: &str = "CProjectionBorderVisual";
const TARGET_METHOD: &str = "_AddBorderInstructions";

struct WinHttpHandle(*mut std::ffi::c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn download_pdb(index: &str, dest: &Path) -> Result<(), String> {
    let ua = to_wide_null("wgc-borderless-win10/1.0");
    let host = to_wide_null("msdl.microsoft.com");
    let method = to_wide_null("GET");
    let path_str = format!("/download/symbols/uDWM.pdb/{index}/uDWM.pdb");
    let path = to_wide_null(&path_str);

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("Could not download Windows symbols.".to_string());
        }
        let _session = WinHttpHandle(session);
        let _ = WinHttpSetTimeouts(session, 10_000, 10_000, 20_000, 20_000);

        let connection = WinHttpConnect(session, PCWSTR(host.as_ptr()), 443, 0);
        if connection.is_null() {
            return Err("Could not download Windows symbols.".to_string());
        }
        let _connection = WinHttpHandle(connection);

        let request = WinHttpOpenRequest(
            connection,
            PCWSTR(method.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            return Err("Could not download Windows symbols.".to_string());
        }
        let _request = WinHttpHandle(request);

        WinHttpSendRequest(request, None, None, 0, 0, 0)
            .map_err(|_| "Could not download Windows symbols.".to_string())?;
        WinHttpReceiveResponse(request, std::ptr::null_mut())
            .map_err(|_| "Could not download Windows symbols.".to_string())?;

        let mut status: u32 = 0;
        let mut status_size = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut _ as *mut _),
            &mut status_size,
            std::ptr::null_mut(),
        )
        .map_err(|_| "Could not download Windows symbols.".to_string())?;
        if status != 200 {
            return Err("Could not download Windows symbols.".to_string());
        }

        let temp_path = dest.with_extension("pdb.download");
        let mut out =
            File::create(&temp_path).map_err(|_| "Could not write Windows symbols.".to_string())?;

        let mut buf = vec![0u8; 65_536];
        let mut total = 0u64;
        loop {
            let mut received = 0u32;
            if WinHttpReadData(
                request,
                buf.as_mut_ptr() as *mut _,
                buf.len() as u32,
                &mut received,
            )
            .is_err()
            {
                drop(out);
                let _ = fs::remove_file(&temp_path);
                return Err("Could not download Windows symbols.".to_string());
            }
            if received == 0 {
                break;
            }
            total += received as u64;
            if total > MAX_PDB_BYTES {
                drop(out);
                let _ = fs::remove_file(&temp_path);
                return Err("Could not download Windows symbols.".to_string());
            }
            if out.write_all(&buf[..received as usize]).is_err() {
                drop(out);
                let _ = fs::remove_file(&temp_path);
                return Err("Could not write Windows symbols.".to_string());
            }
        }
        if total == 0 || out.sync_all().is_err() {
            drop(out);
            let _ = fs::remove_file(&temp_path);
            return Err("Could not download Windows symbols.".to_string());
        }
        drop(out);

        if dest.exists() {
            let _ = fs::remove_file(dest);
        }
        fs::rename(&temp_path, dest).map_err(|_| {
            let _ = fs::remove_file(&temp_path);
            "Could not save Windows symbols.".to_string()
        })?;
    }
    Ok(())
}

pub fn matches_border_symbol(name: &str) -> bool {
    name.contains(TARGET_CLASS) && name.contains(TARGET_METHOD)
}

pub fn resolve_border_rva_from_pdb(pdb_path: &Path) -> Result<u32, String> {
    let file = File::open(pdb_path).map_err(|_| "Could not read Windows symbols.".to_string())?;
    let mut pdb = PDB::open(file).map_err(|_| "Could not read Windows symbols.".to_string())?;
    let address_map = pdb
        .address_map()
        .map_err(|_| "Could not read Windows symbols.".to_string())?;

    let globals = pdb
        .global_symbols()
        .map_err(|_| "Could not read Windows symbols.".to_string())?;
    let mut iter = globals.iter();
    while let Some(sym) = iter
        .next()
        .map_err(|_| "Could not read Windows symbols.".to_string())?
    {
        match sym.parse() {
            Ok(SymbolData::Public(data)) if matches_border_symbol(&data.name.to_string()) => {
                if let Some(rva) = data.offset.to_rva(&address_map) {
                    return Ok(rva.0);
                }
            }
            Ok(SymbolData::Procedure(data)) if matches_border_symbol(&data.name.to_string()) => {
                if let Some(rva) = data.offset.to_rva(&address_map) {
                    return Ok(rva.0);
                }
            }
            _ => {}
        }
    }

    if let Ok(dbi) = pdb.debug_information() {
        if let Ok(mut modules) = dbi.modules() {
            while let Ok(Some(module)) = modules.next() {
                if let Ok(Some(info)) = pdb.module_info(&module) {
                    if let Ok(mut syms) = info.symbols() {
                        while let Ok(Some(sym)) = syms.next() {
                            if let Ok(SymbolData::Procedure(data)) = sym.parse() {
                                if matches_border_symbol(&data.name.to_string()) {
                                    if let Some(rva) = data.offset.to_rva(&address_map) {
                                        return Ok(rva.0);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Err("Border function not found.".to_string())
}

pub fn prepare_hook_config(install_dir: &Path) -> Result<HookConfig, String> {
    let sys_dir = system_directory().ok_or_else(|| "System32 not found.".to_string())?;
    let udwm_path = sys_dir.join("uDWM.dll");
    let udwm_wide = to_wide_null(
        udwm_path
            .to_str()
            .ok_or_else(|| "Could not read uDWM.dll.".to_string())?,
    );

    let index = unsafe {
        let module = LoadLibraryExW(
            PCWSTR(udwm_wide.as_ptr()),
            None,
            DONT_RESOLVE_DLL_REFERENCES,
        )
        .map_err(|_| "Could not read uDWM.dll.".to_string())?;
        let identity = read_pe_pdb_identity(module.0);
        let _ = FreeLibrary(module);
        identity
            .map(|(idx, _)| idx)
            .ok_or_else(|| "Windows symbol ID not found.".to_string())?
    };

    let cache_dir = install_dir.join("symbols").join(&index);
    fs::create_dir_all(&cache_dir)
        .map_err(|_| "Could not create the symbol cache.".to_string())?;

    let pdb_path = cache_dir.join("uDWM.pdb");
    if !pdb_path.exists() {
        download_pdb(&index, &pdb_path)?;
    }

    let rva = resolve_border_rva_from_pdb(&pdb_path)?;
    HookConfig::from_rva_and_index(rva, &index)
        .ok_or_else(|| "Windows symbol ID is invalid.".to_string())
}
