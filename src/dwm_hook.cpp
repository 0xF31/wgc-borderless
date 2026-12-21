#include "dwm_hook.h"

#include <windows.h>
#include <tlhelp32.h>

#include <cwchar>
#include <string>

namespace {
const wchar_t* HookError(DWORD code) {
    switch (code) {
        case kHookUnsupportedWindows: return L"unsupported Windows build";
        case kHookUdwmMissing: return L"uDWM.dll is not loaded";
        case kHookWrongUdwmVersion: return L"Windows version changed";
        case kHookInvalidAddress: return L"invalid symbol address";
        case kHookAlreadyModified: return L"another hook is active";
        case kHookMinHookFailed: return L"hook failed";
        case kHookBusy: return L"hook already in progress";
        default: return L"unknown error";
    }
}

std::wstring BaseName(const std::wstring& path) {
    auto pos = path.find_last_of(L"\\/");
    if (pos == std::wstring::npos) {
        return path;
    }
    return path.substr(pos + 1);
}

bool EnableDebugPrivilege() {
    HANDLE token = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &token))
        return false;
    LUID luid{};
    bool ok = false;
    if (LookupPrivilegeValueW(nullptr, SE_DEBUG_NAME, &luid)) {
        TOKEN_PRIVILEGES privileges{};
        privileges.PrivilegeCount = 1;
        privileges.Privileges[0].Luid = luid;
        privileges.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        SetLastError(ERROR_SUCCESS);
        ok = AdjustTokenPrivileges(token, FALSE, &privileges, 0, nullptr, nullptr) &&
             GetLastError() == ERROR_SUCCESS;
    }
    CloseHandle(token);
    return ok;
}

bool IsSystemDwm(HANDLE process) {
    wchar_t path[MAX_PATH]{}, system[MAX_PATH]{};
    DWORD length = MAX_PATH;
    if (!QueryFullProcessImageNameW(process, 0, path, &length) ||
        !GetSystemDirectoryW(system, MAX_PATH)) return false;
    return _wcsicmp(path, (std::wstring(system) + L"\\dwm.exe").c_str()) == 0;
}

// Locate LoadLibraryW in the remote module, without assuming matching ASLR bases.
void* RemoteLoadLibrary(DWORD pid) {
    HMODULE kernel = GetModuleHandleW(L"kernel32.dll");
    if (!kernel) {
        return nullptr;
    }
    auto local = reinterpret_cast<const BYTE*>(GetProcAddress(kernel, "LoadLibraryW"));
    if (!local) {
        return nullptr;
    }
    HMODULE owner = nullptr;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            reinterpret_cast<LPCWSTR>(local), &owner)) return nullptr;
    wchar_t ownerPath[MAX_PATH]{};
    if (!GetModuleFileNameW(owner, ownerPath, MAX_PATH)) return nullptr;
    auto offset = local - reinterpret_cast<const BYTE*>(owner);
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
    if (snapshot == INVALID_HANDLE_VALUE) return nullptr;
    MODULEENTRY32W module{};
    module.dwSize = sizeof(module);
    void* address = nullptr;
    if (Module32FirstW(snapshot, &module)) {
        do {
            if (_wcsicmp(module.szModule, BaseName(ownerPath).c_str()) == 0 &&
                offset < module.modBaseSize) {
                address = module.modBaseAddr + offset;
                break;
            }
        } while (Module32NextW(snapshot, &module));
    }
    CloseHandle(snapshot);
    return address;
}

uintptr_t RemoteModuleBase(DWORD pid, const std::wstring& dll) {
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
    if (snapshot == INVALID_HANDLE_VALUE) return 0;
    MODULEENTRY32W module{};
    module.dwSize = sizeof(module);
    uintptr_t base = 0;
    if (Module32FirstW(snapshot, &module)) {
        do {
            if (_wcsicmp(module.szExePath, dll.c_str()) == 0) {
                base = reinterpret_cast<uintptr_t>(module.modBaseAddr);
                break;
            }
        } while (Module32NextW(snapshot, &module));
    }
    CloseHandle(snapshot);
    return base;
}

uintptr_t StartHookRva(const std::wstring& dll) {
    HMODULE local = LoadLibraryExW(dll.c_str(), nullptr, DONT_RESOLVE_DLL_REFERENCES);
    if (!local) {
        return 0;
    }
    auto entry = reinterpret_cast<const BYTE*>(GetProcAddress(local, "WgcStartHook"));
    uintptr_t rva = 0;
    if (entry) {
        rva = entry - reinterpret_cast<const BYTE*>(local);
    }
    FreeLibrary(local);
    return rva;
}

bool LoadRemoteDll(HANDLE process, DWORD pid, const std::wstring& dll,
                   uintptr_t& base, std::wstring& error) {
    base = RemoteModuleBase(pid, dll);
    if (base) {
        return true;
    }
    auto start = reinterpret_cast<LPTHREAD_START_ROUTINE>(RemoteLoadLibrary(pid));
    if (!start) {
        error = L"Could not locate LoadLibraryW.";
        return false;
    }
    SIZE_T bytes = (dll.size() + 1) * sizeof(wchar_t);
    void* remotePath = VirtualAllocEx(process, nullptr, bytes,
                                      MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!remotePath) {
        error = L"Could not allocate DWM memory.";
        return false;
    }
    if (!WriteProcessMemory(process, remotePath, dll.c_str(), bytes, nullptr)) {
        VirtualFreeEx(process, remotePath, 0, MEM_RELEASE);
        error = L"Could not pass the DLL path.";
        return false;
    }
    HANDLE thread = CreateRemoteThread(process, nullptr, 0, start, remotePath, 0, nullptr);
    if (!thread) {
        VirtualFreeEx(process, remotePath, 0, MEM_RELEASE);
        error = L"Could not load the DLL into DWM.";
        return false;
    }
    DWORD wait = WaitForSingleObject(thread, 20000);
    CloseHandle(thread);
    if (wait != WAIT_OBJECT_0) {
        // A late LoadLibraryW call may still need the remote path buffer.
        error = L"DLL load timed out.";
        return false;
    }
    VirtualFreeEx(process, remotePath, 0, MEM_RELEASE);
    base = RemoteModuleBase(pid, dll);
    if (!base) {
        error = L"DLL did not load.";
        return false;
    }
    return true;
}

bool StartRemoteHook(HANDLE process, uintptr_t base, uintptr_t startHookRva,
                     const HookConfig& config, std::wstring& error) {
    void* remoteConfig = VirtualAllocEx(process, nullptr, sizeof(config),
                                        MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!remoteConfig) {
        error = L"Could not pass hook parameters.";
        return false;
    }
    if (!WriteProcessMemory(process, remoteConfig, &config, sizeof(config), nullptr)) {
        VirtualFreeEx(process, remoteConfig, 0, MEM_RELEASE);
        error = L"Could not pass hook parameters.";
        return false;
    }
    auto remoteStart = reinterpret_cast<LPTHREAD_START_ROUTINE>(base + startHookRva);
    HANDLE thread = CreateRemoteThread(process, nullptr, 0, remoteStart,
                                       remoteConfig, 0, nullptr);
    if (!thread) {
        VirtualFreeEx(process, remoteConfig, 0, MEM_RELEASE);
        error = L"Could not start the hook.";
        return false;
    }
    DWORD wait = WaitForSingleObject(thread, 30000);
    DWORD code = 0xFFFFFFFF;
    if (wait == WAIT_OBJECT_0) {
        GetExitCodeThread(thread, &code);
        VirtualFreeEx(process, remoteConfig, 0, MEM_RELEASE);
    }
    CloseHandle(thread);
    if (wait != WAIT_OBJECT_0) {
        error = L"Hook response timed out.";
        return false;
    }
    if (code != kHookOk) {
        error = L"Hook failed: " + std::wstring(HookError(code)) +
                L" (" + std::to_wstring(code) + L").";
        return false;
    }
    return true;
}

bool Inject(DWORD pid, const std::wstring& dll, uintptr_t startHookRva,
            const HookConfig& config, std::wstring& error) {
    HANDLE process = OpenProcess(PROCESS_CREATE_THREAD | PROCESS_QUERY_LIMITED_INFORMATION |
                                 PROCESS_VM_OPERATION | PROCESS_VM_WRITE, FALSE, pid);
    if (!process) {
        error = L"Could not open dwm.exe (PID " + std::to_wstring(pid) + L").";
        return false;
    }
    if (!IsSystemDwm(process)) {
        CloseHandle(process);
        error = L"Unexpected dwm.exe process.";
        return false;
    }
    uintptr_t base = 0;
    bool loaded = LoadRemoteDll(process, pid, dll, base, error);
    bool hooked = loaded && StartRemoteHook(process, base, startHookRva, config, error);
    CloseHandle(process);
    return hooked;
}

} // namespace

bool ApplyHook(const std::wstring& dll, const HookConfig& config, std::wstring& error) {
    if (!EnableDebugPrivilege()) {
        error = L"Debug privilege unavailable.";
        return false;
    }
    uintptr_t startHookRva = StartHookRva(dll);
    if (!startHookRva) {
        error = L"Installed DLL is outdated. Restart Windows and retry.";
        return false;
    }
    for (int attempt = 0; attempt < 15; ++attempt) {
        HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if (snapshot == INVALID_HANDLE_VALUE) {
            error = L"Could not list processes.";
            return false;
        }
        PROCESSENTRY32W process{};
        process.dwSize = sizeof(process);
        int found = 0, success = 0;
        if (Process32FirstW(snapshot, &process)) {
            do {
                if (_wcsicmp(process.szExeFile, L"dwm.exe") == 0) {
                    ++found;
                    if (Inject(process.th32ProcessID, dll, startHookRva, config, error))
                        ++success;
                }
            } while (Process32NextW(snapshot, &process));
        }
        CloseHandle(snapshot);
        if (found) return success == found;
        if (attempt != 14) Sleep(2000);
    }
    error = L"dwm.exe not found.";
    return false;
}
