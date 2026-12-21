#include "operations.h"
#include "dialog.h"

#include <windows.h>
#include <shellapi.h>

#include <string>

static_assert(sizeof(void*) == 8, "This project requires x64.");

namespace {
constexpr wchar_t kTitle[] = L"WGC Borderless Win10";

bool IsElevated() {
    HANDLE token = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token)) {
        return false;
    }
    TOKEN_ELEVATION elevation{};
    DWORD size = sizeof(elevation);
    bool elevated = GetTokenInformation(token, TokenElevation, &elevation,
                                        sizeof(elevation), &size) && elevation.TokenIsElevated;
    CloseHandle(token);
    return elevated;
}

} // namespace

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR, int) {
    int argc = 0;
    wchar_t** argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    if (!argv) {
        return 1;
    }
    std::wstring mode;
    if (argc > 1) {
        mode = argv[1];
    }
    bool valid = argc <= 2 && (mode.empty() || mode == L"--background" ||
                               mode == L"--uninstall");
    LocalFree(argv);
    bool background = mode == L"--background";
    bool uninstall = mode == L"--uninstall";
    if (!valid) {
        MessageBoxW(nullptr, L"Usage: wgc-borderless-win10.exe [--uninstall | --background]",
                    kTitle, MB_OK | MB_ICONERROR);
        return 2;
    }
    if (!IsElevated()) {
        if (!background) {
            ShowElevationWarning();
        }
        return 1;
    }
    if (!background) {
        return ShowDialog(instance, uninstall);
    }
    OperationResult result = Background();
    if (result.success) {
        return 0;
    }
    return 1;
}
