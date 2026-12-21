# WGC Yellow Border Remover (Windows 10)

This utility hides the yellow Windows Graphics Capture border on **Windows 10 x64 builds 19044 and 19045**. It downloads the matching Microsoft symbols, loads a DLL into `dwm.exe`, and hooks the border function in memory. It does not modify Windows system files. Run it only on a computer you administer.

## Requirements

- Windows 10 x64, build 19044 or 19045
- Administrator rights to install, remove, or reapply the hook
- Internet access to Microsoft's symbol server when symbols are not cached

Other Windows builds are rejected. A Windows update can change the relevant symbol, so the utility resolves it for the installed build.

## Build

Install Visual Studio 2022 or Build Tools with the C++ desktop tools and Windows SDK. In the **x64 Native Tools Command Prompt**, run:

```cmd
nmake
```

The executable is written to `build\bin\wgc-borderless-win10.exe`. The DLL and intermediate files are written to `build\obj`. Run `nmake clean` to remove generated files. The `build` directory is excluded from Git; this repository contains source code, not a prebuilt release.

## Use

Run the executable as administrator and choose **Install** or **Uninstall**. Starting it without administrator rights shows a warning and makes no changes.

Install copies the executable and DLL into `%ProgramFiles%\WgcBorderlessWin10`, caches symbols there, and registers a task for the installing user. The task runs at sign-in with `--background` to reapply the hook without opening a window. The program writes `app.log` in the install directory.

Uninstall removes the task and installed files. Windows may keep the loaded DLL in use until restart, so **restart Windows after uninstalling** to complete cleanup. The executable also accepts `--uninstall` to open the dialog and start removal.

## Source layout

- `src/app.cpp` and `src/dialog.cpp`: entry point and user interface
- `src/operations.cpp` and `src/startup_task.cpp`: installation and sign-in task
- `src/pdb.cpp` and `src/dwm_hook.cpp`: symbol lookup and hook setup
- `src/border_hook.cpp`: DLL loaded into DWM
- `include/`: shared declarations and Windows build check
- `resources/`: dialog, manifest, and version information
- `third_party/minhook/`: bundled MinHook source

## Credits and licenses

- [DWM Custom Projection Border](https://github.com/ramensoftware/windhawk-mods/blob/main/mods/dwm-custom-projection-border.wh.cpp)
- [MinHook](https://github.com/TsudaKageyu/minhook)

This project is licensed under [MIT](LICENSE). Bundled MinHook retains [its own license](third_party/minhook/LICENSE).
