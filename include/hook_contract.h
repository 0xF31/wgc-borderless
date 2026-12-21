#pragma once

#include <windows.h>

struct HookConfig {
    DWORD functionRva;
    wchar_t pdbIndex[64];
};

// Return codes from WgcStartHook, called through CreateRemoteThread.
enum HookResult : DWORD {
    kHookOk = 0,
    kHookUnsupportedWindows = 1,
    kHookUdwmMissing = 2,
    kHookWrongUdwmVersion = 3,
    kHookInvalidAddress = 4,
    kHookAlreadyModified = 5,
    kHookMinHookFailed = 6,
    kHookBusy = 7,
};
