#include "hook_contract.h"
#include "pdb_identity.h"
#include "supported_windows.h"

#include <MinHook.h>

#include <cstdint>
#include <string>

static_assert(sizeof(void*) == 8, "This project requires x64.");

namespace {
volatile LONG hookState = 0;

HRESULT WINAPI NoBorder(void*, const RECT*, unsigned, const void*) {
    return S_OK;
}

bool LooksHooked(const uint8_t* address) {
    return address[0] == 0xE9 || address[0] == 0xEB ||
           (address[0] == 0xFF && address[1] == 0x25) ||
           (address[0] == 0x48 && address[1] == 0xB8 &&
            address[10] == 0xFF && address[11] == 0xE0);
}
} // namespace

extern "C" __declspec(dllexport) DWORD WINAPI WgcStartHook(void* parameter) {
    if (!parameter) return kHookInvalidAddress;
    LONG prior = InterlockedCompareExchange(&hookState, 1, 0);
    if (prior == 2) return kHookOk;
    if (prior != 0) return kHookBusy;

    DWORD result = kHookOk;
    auto config = static_cast<const HookConfig*>(parameter);
    do {
        if (!IsSupportedWindowsBuild()) { result = kHookUnsupportedWindows; break; }
        HMODULE udwm = GetModuleHandleW(L"uDWM.dll");
        if (!udwm) { result = kHookUdwmMissing; break; }
        std::wstring index;
        if (!WgcPdbIndex(udwm, index) ||
            wcsnlen_s(config->pdbIndex, 64) >= 64 ||
            _wcsicmp(index.c_str(), config->pdbIndex) != 0) {
            result = kHookWrongUdwmVersion;
            break;
        }
        auto base = reinterpret_cast<const uint8_t*>(udwm);
        auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
        auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(base + dos->e_lfanew);
        if (!config->functionRva ||
            !WgcInImage(config->functionRva, 12, nt->OptionalHeader.SizeOfImage)) {
            result = kHookInvalidAddress;
            break;
        }
        auto target = const_cast<uint8_t*>(base + config->functionRva);
        if (LooksHooked(target)) { result = kHookAlreadyModified; break; }
        if (MH_Initialize() != MH_OK ||
            MH_CreateHook(target, reinterpret_cast<void*>(&NoBorder), nullptr) != MH_OK ||
            MH_EnableHook(target) != MH_OK) {
            result = kHookMinHookFailed;
            break;
        }
    } while (false);
    InterlockedExchange(&hookState, result == kHookOk ? 2 : 0);
    return result;
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, void*) {
    if (reason == DLL_PROCESS_ATTACH) DisableThreadLibraryCalls(instance);
    return TRUE;
}
