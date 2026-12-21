# WGC Yellow Border Remover (Windows 10)

This utility hides the yellow Windows Graphics Capture border on **Windows 10 x64 builds 19044 and 19045**. It downloads the matching Microsoft symbols, loads a DLL into `dwm.exe`, and hooks the border function in memory. It does not modify Windows system files. Run it only on a computer you administer.

## Requirements

- Windows 10 x64, build 19044 or 19045
- Administrator rights to install, remove, or reapply the hook
- Internet access to Microsoft's symbol server when symbols are not cached

Other Windows builds are rejected. A Windows update can change the relevant symbol, so the utility resolves it for the installed build.

## Use

Run the executable as administrator and choose **Install** or **Uninstall**.

## Build

Install Visual Studio 2022 or Build Tools with the C++ desktop tools and Windows SDK. In the **x64 Native Tools Command Prompt**, run:

```cmd
nmake
```

## Credits and licenses

- [DWM Custom Projection Border](https://github.com/ramensoftware/windhawk-mods/blob/main/mods/dwm-custom-projection-border.wh.cpp)
- [MinHook](https://github.com/TsudaKageyu/minhook)

This project is licensed under [MIT](LICENSE). Bundled MinHook retains [its own license](third_party/minhook/LICENSE).
