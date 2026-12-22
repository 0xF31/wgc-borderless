use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo_root = manifest_dir
        .parent()
        .expect("expected workspace root")
        .to_path_buf();
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".to_string());
    let target = env::var("TARGET").unwrap_or_else(|_| "x86_64-pc-windows-msvc".to_string());

    for rel in [
        "app/icons",
        "crates/shared/Cargo.toml",
        "crates/shared/src/lib.rs",
        "crates/hook/Cargo.toml",
        "crates/hook/build.rs",
        "crates/hook/src/lib.rs",
    ] {
        println!("cargo:rerun-if-changed={}", repo_root.join(rel).display());
    }

    let dll_target_dir = out_dir.join("hook_dll_target");
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(cargo);
    cmd.current_dir(&repo_root)
        .arg("build")
        .arg("-p")
        .arg("wgc-hook")
        .arg("--target")
        .arg(&target)
        .arg("--target-dir")
        .arg(&dll_target_dir);
    if profile == "release" {
        cmd.arg("--release");
    }
    let status = cmd
        .status()
        .expect("failed to invoke cargo to build wgc-hook DLL");
    assert!(status.success(), "building wgc-hook DLL failed");

    let built_dll = dll_target_dir
        .join(&target)
        .join(&profile)
        .join("wgc_border_hook.dll");
    let dest_dll = out_dir.join("wgc_border_hook.dll");
    fs::copy(&built_dll, &dest_dll).unwrap_or_else(|e| {
        panic!(
            "failed to copy built DLL {} -> {}: {e}",
            built_dll.display(),
            dest_dll.display()
        )
    });
    assert!(
        fs::metadata(&dest_dll).map(|m| m.len() > 0).unwrap_or(false),
        "wgc_border_hook.dll is empty"
    );

    tauri_build::build();
}
