# WGC Borderless Win10

Hides the yellow Windows Graphics Capture border on **Windows 10 x64 (builds 19044 and 19045)**.

Written in pure Rust + Tauri 2. It downloads matching Microsoft symbols, resolves the border symbol (`pdb`), injects a pure-Rust x64 hook DLL (`retour`) into `dwm.exe`, and hooks the border call in memory without touching Windows system files.

## Requirements

- Windows 10 x64, build `19044` or `19045`
- Administrator rights
- Internet access on first install (Microsoft symbol server)
- Microsoft Edge WebView2 Runtime

## Build

Requires Rust (`x86_64-pc-windows-msvc`) and Visual Studio C++ Build Tools (linker).

```powershell
cargo build --release
```

Output: `target\release\wgc-borderless-win10.exe` (embeds the hook DLL automatically).

## Usage

Run `wgc-borderless-win10.exe` as administrator and click **Install patch** or **Uninstall patch**.

- **Install:** copies the binary and DLL to `%ProgramFiles%\WgcBorderlessWin10`, caches symbols, applies the hook, and creates a sign-in task (`--background`, headless).
- **Uninstall:** removes the sign-in task and schedules file cleanup. Restart Windows after uninstalling so `dwm.exe` releases the DLL.

## Structure

```text
app/             Tauri 2 desktop app (domain/, infra/, commands, tauri.conf.json)
crates/shared/   Shared hook ABI, Windows build check, PE RSDS parser
crates/hook/     Pure-Rust x64 DLL injected into dwm.exe
ui/              Dark desktop UI (HTML, CSS, JS, bundled Geist font)
```

## Credits & License

- [DWM Custom Projection Border](https://github.com/ramensoftware/windhawk-mods/blob/main/mods/dwm-custom-projection-border.wh.cpp)
- [retour](https://github.com/Hpmason/retour-rs) · [pdb](https://github.com/willglynn/pdb) · [windows-rs](https://github.com/microsoft/windows-rs)

Licensed under [MIT](LICENSE).
