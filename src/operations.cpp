#include "operations.h"
#include "dwm_hook.h"
#include "pdb.h"
#include "startup_task.h"
#include "supported_windows.h"

#include <windows.h>
#include <shlobj.h>

#include <cwchar>
#include <string>

namespace {
constexpr int kDllResource = 101;
constexpr wchar_t kFolderName[] = L"WgcBorderlessWin10";
constexpr wchar_t kExeName[] = L"wgc-borderless-win10.exe";
constexpr wchar_t kDllName[] = L"wgc_border_hook.dll";

std::wstring OwnPath() {
    wchar_t path[MAX_PATH]{};
    DWORD size = GetModuleFileNameW(nullptr, path, MAX_PATH);
    if (size == 0 || size >= MAX_PATH) {
        return L"";
    }
    return path;
}

std::wstring InstallDir() {
    PWSTR programFiles = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_ProgramFiles, 0, nullptr, &programFiles)))
        return L"";
    std::wstring path = std::wstring(programFiles) + L"\\" + kFolderName;
    CoTaskMemFree(programFiles);
    return path;
}

void AppendLog(const std::wstring& message) {
    std::wstring dir = InstallDir();
    if (dir.empty()) return;
    std::wstring file = dir + L"\\app.log";
    HANDLE out = CreateFileW(file.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ,
                             nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (out == INVALID_HANDLE_VALUE) return;
    SYSTEMTIME now{};
    GetLocalTime(&now);
    wchar_t stamp[64]{};
    swprintf_s(stamp, L"[%04u-%02u-%02u %02u:%02u:%02u] ",
               now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond);
    std::wstring line = std::wstring(stamp) + message + L"\r\n";
    int size = WideCharToMultiByte(CP_UTF8, 0, line.c_str(), -1,
                                   nullptr, 0, nullptr, nullptr);
    if (size > 1) {
        std::string utf8(static_cast<size_t>(size), '\0');
        WideCharToMultiByte(CP_UTF8, 0, line.c_str(), -1,
                            &utf8[0], size, nullptr, nullptr);
        DWORD written = 0;
        WriteFile(out, utf8.data(), static_cast<DWORD>(size - 1), &written, nullptr);
    }
    CloseHandle(out);
}

bool ExtractDll(const std::wstring& destination) {
    HRSRC resource = FindResourceW(nullptr, MAKEINTRESOURCEW(kDllResource), RT_RCDATA);
    if (!resource) return false;
    HGLOBAL loaded = LoadResource(nullptr, resource);
    DWORD size = SizeofResource(nullptr, resource);
    const void* data = loaded ? LockResource(loaded) : nullptr;
    if (!data || !size) return false;
    HANDLE out = CreateFileW(destination.c_str(), GENERIC_WRITE, 0, nullptr,
                             CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (out == INVALID_HANDLE_VALUE) return false;
    DWORD written = 0;
    bool ok = WriteFile(out, data, size, &written, nullptr) && written == size &&
              FlushFileBuffers(out);
    CloseHandle(out);
    return ok;
}

bool DeleteOrSchedule(const std::wstring& file) {
    if (DeleteFileW(file.c_str())) return true;
    DWORD error = GetLastError();
    if (error == ERROR_FILE_NOT_FOUND || error == ERROR_PATH_NOT_FOUND) return true;
    // DWM holds the injected DLL open, so that one file can only be renamed out
    // of the way at boot. Everything else is deleted immediately.
    return MoveFileExW(file.c_str(), nullptr, MOVEFILE_DELAY_UNTIL_REBOOT) != FALSE;
}

bool RemoveInstallTree(const std::wstring& path) {
    WIN32_FIND_DATAW data{};
    HANDLE find = FindFirstFileW((path + L"\\*").c_str(), &data);
    if (find != INVALID_HANDLE_VALUE) {
        do {
            if (wcscmp(data.cFileName, L".") == 0 || wcscmp(data.cFileName, L"..") == 0) {
                continue;
            }
            std::wstring child = path + L"\\" + data.cFileName;
            bool ok = (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)
                          ? RemoveInstallTree(child)
                          : DeleteOrSchedule(child);
            if (!ok) {
                FindClose(find);
                return false;
            }
        } while (FindNextFileW(find, &data));
        FindClose(find);
    }
    if (RemoveDirectoryW(path.c_str())) return true;
    DWORD error = GetLastError();
    if (error == ERROR_FILE_NOT_FOUND || error == ERROR_PATH_NOT_FOUND) return true;
    return MoveFileExW(path.c_str(), nullptr, MOVEFILE_DELAY_UNTIL_REBOOT) != FALSE;
}

OperationResult InstallCore() {
    if (!IsSupportedWindowsBuild()) {
        return {false, L"Unsupported Windows build."};
    }
    std::wstring dir = InstallDir();
    if (dir.empty()) {
        return {false, L"Install path unavailable."};
    }
    if (!CreateDirectoryW(dir.c_str(), nullptr) && GetLastError() != ERROR_ALREADY_EXISTS) {
        return {false, L"Could not create install folder."};
    }
    std::wstring exe = dir + L"\\" + kExeName;
    std::wstring dll = dir + L"\\" + kDllName;
    std::wstring own = OwnPath();
    if (own.empty()) {
        return {false, L"Executable path unavailable."};
    }
    bool runningInstalled = _wcsicmp(own.c_str(), exe.c_str()) == 0;
    // Replace the DLL first. A loaded DLL is locked, so a reboot is required
    // before updating an installation from a previous version.
    bool dllMissing = GetFileAttributesW(dll.c_str()) == INVALID_FILE_ATTRIBUTES;
    if (!runningInstalled || dllMissing) {
        if (!ExtractDll(dll)) {
            return {false, L"Previous DLL is in use. Restart Windows and retry."};
        }
    }
    if (!runningInstalled && !CopyFileW(own.c_str(), exe.c_str(), FALSE)) {
        return {false, L"Could not update the executable."};
    }
    HookConfig config{};
    std::wstring error;
    if (!PrepareHookConfig(dir, config, error)) {
        return {false, error};
    }
    if (!ApplyHook(dll, config, error)) {
        return {false, error};
    }
    HRESULT hr = RegisterStartupTask(exe);
    if (FAILED(hr)) {
        return {false, L"Applied, but startup setup failed."};
    }
    return {true, L"Applied."};
}

OperationResult BackgroundCore() {
    if (!IsSupportedWindowsBuild()) {
        return {false, L"Unsupported Windows build."};
    }
    std::wstring dir = InstallDir();
    if (dir.empty()) {
        return {false, L"Install path unavailable."};
    }
    std::wstring dll = dir + L"\\" + kDllName;
    if (GetFileAttributesW(dll.c_str()) == INVALID_FILE_ATTRIBUTES) {
        return {false, L"Installed DLL not found."};
    }
    HookConfig config{};
    std::wstring error;
    if (!PrepareHookConfig(dir, config, error)) {
        return {false, error};
    }
    if (!ApplyHook(dll, config, error)) {
        return {false, error};
    }
    return {true, L"Applied."};
}

} // namespace

OperationResult Install() {
    OperationResult result = InstallCore();
    AppendLog(result.message);
    return result;
}

OperationResult Background() {
    OperationResult result = BackgroundCore();
    AppendLog(result.message);
    return result;
}

OperationResult Uninstall() {
    HRESULT hr = RemoveStartupTask();
    if (FAILED(hr)) {
        return {false, L"Could not remove the startup task."};
    }
    std::wstring dir = InstallDir();
    if (dir.empty()) {
        return {false, L"Install path unavailable."};
    }
    if (GetFileAttributesW(dir.c_str()) == INVALID_FILE_ATTRIBUTES) {
        return {true, L"Removed."};
    }
    if (!RemoveInstallTree(dir)) {
        return {false, L"Startup disabled. File cleanup failed."};
    }
    return {true, L"Removed. Restart Windows to finish."};
}
