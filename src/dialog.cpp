#include "dialog.h"
#include "operations.h"
#include "resource_ids.h"

#include <windows.h>
#include <commctrl.h>

#include <string>

namespace {
constexpr wchar_t kTitle[] = L"WGC Borderless Win10";
constexpr UINT kOperationFinished = WM_APP + 1;
constexpr UINT kStartUninstall = WM_APP + 2;

struct DialogState {
    HWND window = nullptr;
    HANDLE worker = nullptr;
    bool busy = false;
    bool uninstall = false;
    OperationResult result{false, L""};
};

DWORD WINAPI OperationThread(void* parameter) {
    auto& state = *static_cast<DialogState*>(parameter);
    if (state.uninstall) {
        state.result = Uninstall();
    } else {
        state.result = Install();
    }
    PostMessageW(state.window, kOperationFinished, 0, 0);
    return 0;
}

void StartOperation(DialogState& state, bool uninstall) {
    if (state.busy) {
        return;
    }
    state.result = {false, L""};
    state.uninstall = uninstall;
    state.busy = true;
    EnableWindow(GetDlgItem(state.window, IDC_INSTALL), FALSE);
    EnableWindow(GetDlgItem(state.window, IDC_UNINSTALL), FALSE);
    const wchar_t* status = L"Installing...";
    if (uninstall) {
        status = L"Uninstalling...";
    }
    SetDlgItemTextW(state.window, IDC_STATUS, status);
    HWND progress = GetDlgItem(state.window, IDC_PROGRESS);
    ShowWindow(progress, SW_SHOW);
    SendMessageW(progress, PBM_SETMARQUEE, TRUE, 0);
    state.worker = CreateThread(nullptr, 0, OperationThread, &state, 0, nullptr);
    if (!state.worker) {
        state.result = {false, L"Could not start the operation."};
        state.busy = false;
        SendMessageW(progress, PBM_SETMARQUEE, FALSE, 0);
        ShowWindow(progress, SW_HIDE);
        SetDlgItemTextW(state.window, IDC_STATUS, L"Ready.");
        EnableWindow(GetDlgItem(state.window, IDC_INSTALL), TRUE);
        EnableWindow(GetDlgItem(state.window, IDC_UNINSTALL), TRUE);
        MessageBoxW(state.window, state.result.message.c_str(), kTitle,
                    MB_OK | MB_ICONERROR);
    }
}

void FinishOperation(DialogState& state) {
    CloseHandle(state.worker);
    state.worker = nullptr;
    state.busy = false;
    SendDlgItemMessageW(state.window, IDC_PROGRESS, PBM_SETMARQUEE, FALSE, 0);
    ShowWindow(GetDlgItem(state.window, IDC_PROGRESS), SW_HIDE);
    SetDlgItemTextW(state.window, IDC_STATUS, L"Ready.");
    EnableWindow(GetDlgItem(state.window, IDC_INSTALL), TRUE);
    EnableWindow(GetDlgItem(state.window, IDC_UNINSTALL), TRUE);
    UINT icon = MB_ICONERROR;
    if (state.result.success) {
        icon = MB_ICONINFORMATION;
    }
    MessageBoxW(state.window, state.result.message.c_str(), kTitle, MB_OK | icon);
}

INT_PTR CALLBACK DialogProcedure(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
    auto* state = reinterpret_cast<DialogState*>(GetWindowLongPtrW(window, GWLP_USERDATA));
    if (message == WM_INITDIALOG) {
        state = reinterpret_cast<DialogState*>(lparam);
        state->window = window;
        SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(state));
        if (state->uninstall) {
            PostMessageW(window, kStartUninstall, 0, 0);
        }
        return TRUE;
    }
    if (!state) {
        return FALSE;
    }
    switch (message) {
        case WM_COMMAND:
            if (LOWORD(wparam) == IDC_INSTALL) {
                StartOperation(*state, false);
            } else if (LOWORD(wparam) == IDC_UNINSTALL) {
                StartOperation(*state, true);
            } else if (LOWORD(wparam) == IDCANCEL && !state->busy) {
                EndDialog(window, 0);
            } else {
                return FALSE;
            }
            return TRUE;
        case kStartUninstall:
            StartOperation(*state, true);
            return TRUE;
        case kOperationFinished:
            FinishOperation(*state);
            return TRUE;
        case WM_CLOSE:
            if (!state->busy) {
                EndDialog(window, 0);
            }
            return TRUE;
    }
    return FALSE;
}

} // namespace

void ShowElevationWarning() {
    wchar_t systemText[512]{};
    DWORD length = FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM |
        FORMAT_MESSAGE_IGNORE_INSERTS, nullptr, ERROR_ELEVATION_REQUIRED, 0,
        systemText, static_cast<DWORD>(sizeof(systemText) / sizeof(systemText[0])), nullptr);
    std::wstring message = L"Administrator access is required.";
    if (length) {
        message += L"\n\n" + std::wstring(systemText, length);
    }
    MessageBoxW(nullptr, message.c_str(), kTitle, MB_OK | MB_ICONWARNING);
}

int ShowDialog(HINSTANCE instance, bool uninstall) {
    INITCOMMONCONTROLSEX controls{sizeof(controls), ICC_PROGRESS_CLASS};
    if (!InitCommonControlsEx(&controls)) {
        MessageBoxW(nullptr, L"Could not initialize the interface.", kTitle,
                    MB_OK | MB_ICONERROR);
        return 1;
    }
    DialogState state;
    state.uninstall = uninstall;
    INT_PTR result = DialogBoxParamW(instance, MAKEINTRESOURCEW(IDD_MAIN), nullptr,
                                    DialogProcedure, reinterpret_cast<LPARAM>(&state));
    if (result == -1) {
        MessageBoxW(nullptr, L"Could not open the application window.", kTitle,
                    MB_OK | MB_ICONERROR);
        return 1;
    }
    if (!state.result.message.empty() && !state.result.success) {
        return 1;
    }
    return 0;
}
