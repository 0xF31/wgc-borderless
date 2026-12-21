#pragma once

#include <windows.h>

inline bool IsSupportedWindowsBuild() {
    using RtlGetVersionFn = LONG (WINAPI*)(OSVERSIONINFOEXW*);
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    auto getVersion = reinterpret_cast<RtlGetVersionFn>(
        ntdll ? GetProcAddress(ntdll, "RtlGetVersion") : nullptr);
    OSVERSIONINFOEXW version{};
    version.dwOSVersionInfoSize = sizeof(version);
    return getVersion && getVersion(&version) == 0 &&
           version.dwMajorVersion == 10 &&
           (version.dwBuildNumber == 19044 || version.dwBuildNumber == 19045);
}
