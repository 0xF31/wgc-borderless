#include "startup_task.h"

#include <sddl.h>
#include <taskschd.h>
#include <wrl/client.h>

#include <vector>

using Microsoft::WRL::ComPtr;

namespace {
constexpr wchar_t kTaskName[] = L"WgcBorderlessWin10";

bool CurrentUserSid(std::wstring& sid) {
    HANDLE token = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token)) {
        return false;
    }
    DWORD size = 0;
    GetTokenInformation(token, TokenUser, nullptr, 0, &size);
    bool ok = false;
    if (size) {
        std::vector<uint8_t> buffer(size);
        if (GetTokenInformation(token, TokenUser, buffer.data(), size, &size)) {
            auto user = reinterpret_cast<TOKEN_USER*>(buffer.data());
            wchar_t* text = nullptr;
            if (ConvertSidToStringSidW(user->User.Sid, &text)) {
                sid = text;
                LocalFree(text);
                ok = true;
            }
        }
    }
    CloseHandle(token);
    return ok;
}

struct Bstr {
    BSTR value;
    explicit Bstr(const wchar_t* text) : value(SysAllocString(text)) {}
    ~Bstr() { SysFreeString(value); }
    operator BSTR() const { return value; }
};

struct ComScope {
    HRESULT result = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    ~ComScope() {
        if (SUCCEEDED(result)) {
            CoUninitialize();
        }
    }
};

HRESULT OpenTaskFolder(ComPtr<ITaskService>& service, ComPtr<ITaskFolder>& folder) {
    HRESULT hr = CoCreateInstance(CLSID_TaskScheduler, nullptr, CLSCTX_INPROC_SERVER,
                                  IID_PPV_ARGS(service.GetAddressOf()));
    if (FAILED(hr)) {
        return hr;
    }
    VARIANT empty{};
    hr = service->Connect(empty, empty, empty, empty);
    if (FAILED(hr)) {
        return hr;
    }
    return service->GetFolder(Bstr(L"\\"), folder.GetAddressOf());
}

// The task runs as the account that installed it, under its interactive token.
// It asks for the highest run level, which the elevated installer already holds,
// so no stored password and no SYSTEM identity are involved.
HRESULT ConfigurePrincipal(ITaskDefinition* task, const std::wstring& sid) {
    ComPtr<IPrincipal> principal;
    HRESULT hr = task->get_Principal(principal.GetAddressOf());
    if (FAILED(hr)) {
        return hr;
    }
    hr = principal->put_UserId(Bstr(sid.c_str()));
    if (FAILED(hr)) {
        return hr;
    }
    hr = principal->put_LogonType(TASK_LOGON_INTERACTIVE_TOKEN);
    if (FAILED(hr)) {
        return hr;
    }
    return principal->put_RunLevel(TASK_RUNLEVEL_HIGHEST);
}

HRESULT ConfigureSettings(ITaskDefinition* task) {
    ComPtr<ITaskSettings> settings;
    HRESULT hr = task->get_Settings(settings.GetAddressOf());
    if (FAILED(hr)) {
        return hr;
    }
    hr = settings->put_StartWhenAvailable(VARIANT_TRUE);
    if (FAILED(hr)) {
        return hr;
    }
    // A laptop logging on should still reapply the hook; the task finishes in
    // seconds and the power conditions only suppress it.
    hr = settings->put_DisallowStartIfOnBatteries(VARIANT_FALSE);
    if (FAILED(hr)) {
        return hr;
    }
    hr = settings->put_StopIfGoingOnBatteries(VARIANT_FALSE);
    if (FAILED(hr)) {
        return hr;
    }
    hr = settings->put_ExecutionTimeLimit(Bstr(L"PT5M"));
    if (FAILED(hr)) {
        return hr;
    }
    return settings->put_MultipleInstances(TASK_INSTANCES_IGNORE_NEW);
}

HRESULT AddLogonTrigger(ITaskDefinition* task) {
    ComPtr<ITriggerCollection> triggers;
    HRESULT hr = task->get_Triggers(triggers.GetAddressOf());
    if (FAILED(hr)) {
        return hr;
    }
    ComPtr<ITrigger> trigger;
    hr = triggers->Create(TASK_TRIGGER_LOGON, trigger.GetAddressOf());
    if (FAILED(hr)) {
        return hr;
    }
    return trigger->put_Enabled(VARIANT_TRUE);
}

HRESULT ConfigureAction(ITaskDefinition* task, const std::wstring& executable) {
    ComPtr<IActionCollection> actions;
    HRESULT hr = task->get_Actions(actions.GetAddressOf());
    if (FAILED(hr)) {
        return hr;
    }
    ComPtr<IAction> action;
    hr = actions->Create(TASK_ACTION_EXEC, action.GetAddressOf());
    if (FAILED(hr)) {
        return hr;
    }
    ComPtr<IExecAction> command;
    hr = action.As(&command);
    if (FAILED(hr)) {
        return hr;
    }
    hr = command->put_Path(Bstr(executable.c_str()));
    if (FAILED(hr)) {
        return hr;
    }
    return command->put_Arguments(Bstr(L"--background"));
}

HRESULT SaveTask(ITaskFolder* folder, ITaskDefinition* task, const std::wstring& sid) {
    VARIANT empty{};
    VARIANT user{};
    user.vt = VT_BSTR;
    user.bstrVal = SysAllocString(sid.c_str());
    ComPtr<IRegisteredTask> registered;
    HRESULT hr = folder->RegisterTaskDefinition(Bstr(kTaskName), task, TASK_CREATE_OR_UPDATE,
        user, empty, TASK_LOGON_INTERACTIVE_TOKEN, empty, registered.GetAddressOf());
    VariantClear(&user);
    return hr;
}
} // namespace

HRESULT RegisterStartupTask(const std::wstring& executable) {
    ComScope com;
    if (FAILED(com.result)) {
        return com.result;
    }
    std::wstring sid;
    if (!CurrentUserSid(sid)) {
        return HRESULT_FROM_WIN32(GetLastError());
    }
    ComPtr<ITaskService> service;
    ComPtr<ITaskFolder> folder;
    HRESULT hr = OpenTaskFolder(service, folder);
    if (FAILED(hr)) {
        return hr;
    }
    ComPtr<ITaskDefinition> task;
    hr = service->NewTask(0, task.GetAddressOf());
    if (FAILED(hr)) {
        return hr;
    }
    hr = ConfigurePrincipal(task.Get(), sid);
    if (FAILED(hr)) {
        return hr;
    }
    hr = ConfigureSettings(task.Get());
    if (FAILED(hr)) {
        return hr;
    }
    hr = AddLogonTrigger(task.Get());
    if (FAILED(hr)) {
        return hr;
    }
    hr = ConfigureAction(task.Get(), executable);
    if (FAILED(hr)) {
        return hr;
    }
    return SaveTask(folder.Get(), task.Get(), sid);
}

HRESULT RemoveStartupTask() {
    ComScope com;
    if (FAILED(com.result)) {
        return com.result;
    }
    ComPtr<ITaskService> service;
    ComPtr<ITaskFolder> folder;
    HRESULT hr = OpenTaskFolder(service, folder);
    if (FAILED(hr)) {
        return hr;
    }
    hr = folder->DeleteTask(Bstr(kTaskName), 0);
    if (hr == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)) {
        return S_OK;
    }
    return hr;
}
