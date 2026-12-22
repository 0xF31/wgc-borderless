# WGC Borderless Win10

Hides the yellow **Windows Graphics Capture (WGC)** border on **Windows 10 x64 (builds 19044 and 19045)**.

Written in Rust with Tauri 2. It downloads matching Microsoft symbols, resolves the border symbol, injects a pure-Rust x64 hook DLL into `dwm.exe`, and hooks the border call in memory without touching Windows system files.

## Requirements

- Windows 10 x64, build `19044` or `19045`.
- Administrator rights to install or uninstall the patch.
- [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/).
- Internet access to download Microsoft symbols when they are not cached.

## Usage

1. Download [wgc-borderless-win10.exe](https://github.com/0xF31/wgc-yellow-border-remover/releases/download/v1.0.0/wgc-borderless-win10.exe).
2. Right-click the executable and select **Run as administrator**.
3. Click **Install patch** to apply it immediately.

Installation stores the app, hook DLL, and cached symbols in `%ProgramFiles%\WgcBorderlessWin10` and creates a scheduled task to reapply the patch at sign-in.

To uninstall, run the app as administrator, click **Uninstall patch**, and restart Windows to finish removing files still in use.

## Build

On Windows, install stable Rust with the `x86_64-pc-windows-msvc` toolchain and Visual Studio Build Tools with the **Desktop development with C++** workload (including a Windows SDK). See [Tauri's Windows prerequisites](https://v2.tauri.app/start/prerequisites/#windows) for setup instructions.

```powershell
cargo build --release --locked
```

## Credits

- [DWM Custom Projection Border](https://github.com/ramensoftware/windhawk-mods/blob/main/mods/dwm-custom-projection-border.wh.cpp)
- [retour](https://github.com/Hpmason/retour-rs) · [pdb](https://github.com/getsentry/pdb) · [windows-rs](https://github.com/microsoft/windows-rs)

Licensed under [MIT](LICENSE).
