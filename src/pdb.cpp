#include "pdb.h"
#include "pdb_identity.h"

#include <dbghelp.h>
#include <winhttp.h>

#include <cstdint>
#include <cstring>
#include <string>

namespace {
constexpr char kSymbol[] = "CProjectionBorderVisual::_AddBorderInstructions";

struct SymbolResult { DWORD64 address = 0; };
BOOL CALLBACK FindBorderSymbol(PSYMBOL_INFO symbol, ULONG, PVOID context) {
    auto result = static_cast<SymbolResult*>(context);
    if (strstr(symbol->Name, kSymbol) != nullptr) {
        result->address = symbol->Address;
        return FALSE;
    }
    return TRUE;
}

bool MakeDirectory(const std::wstring& path) {
    return CreateDirectoryW(path.c_str(), nullptr) || GetLastError() == ERROR_ALREADY_EXISTS;
}

bool DownloadPdb(const std::wstring& index, const std::wstring& file) {
    HINTERNET session = WinHttpOpen(L"wgc-borderless-win10/0.2",
        WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_NO_PROXY_NAME,
        WINHTTP_NO_PROXY_BYPASS, 0);
    if (!session) return false;
    WinHttpSetTimeouts(session, 10000, 10000, 20000, 20000);
    HINTERNET connection = WinHttpConnect(session, L"msdl.microsoft.com",
                                          INTERNET_DEFAULT_HTTPS_PORT, 0);
    std::wstring url = L"/download/symbols/uDWM.pdb/" + index + L"/uDWM.pdb";
    HINTERNET request = connection ? WinHttpOpenRequest(connection, L"GET", url.c_str(),
        nullptr, WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, WINHTTP_FLAG_SECURE) : nullptr;
    bool ok = false;
    if (request && WinHttpSendRequest(request, WINHTTP_NO_ADDITIONAL_HEADERS, 0,
                                      WINHTTP_NO_REQUEST_DATA, 0, 0, 0) &&
        WinHttpReceiveResponse(request, nullptr)) {
        DWORD status = 0, size = sizeof(status);
        if (WinHttpQueryHeaders(request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                                WINHTTP_HEADER_NAME_BY_INDEX, &status, &size,
                                WINHTTP_NO_HEADER_INDEX) && status == 200) {
            std::wstring temporary = file + L".download";
            HANDLE out = CreateFileW(temporary.c_str(), GENERIC_WRITE, 0, nullptr,
                                     CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
            if (out != INVALID_HANDLE_VALUE) {
                uint8_t buffer[65536];
                uint64_t total = 0;
                ok = true;
                while (ok) {
                    DWORD received = 0;
                    if (!WinHttpReadData(request, buffer, sizeof(buffer), &received)) {
                        ok = false;
                        break;
                    }
                    if (!received) break;
                    total += received;
                    if (total > 256ull * 1024 * 1024) { ok = false; break; }
                    DWORD written = 0;
                    if (!WriteFile(out, buffer, received, &written, nullptr) || written != received)
                        ok = false;
                }
                if (!FlushFileBuffers(out)) ok = false;
                CloseHandle(out);
                if (!total || !ok || !MoveFileExW(temporary.c_str(), file.c_str(),
                                                   MOVEFILE_REPLACE_EXISTING)) {
                    DeleteFileW(temporary.c_str());
                    ok = false;
                }
            }
        }
    }
    if (request) WinHttpCloseHandle(request);
    if (connection) WinHttpCloseHandle(connection);
    WinHttpCloseHandle(session);
    return ok;
}
} // namespace

bool PrepareHookConfig(const std::wstring& installDir, HookConfig& config,
                       std::wstring& error) {
    wchar_t systemDir[MAX_PATH]{};
    if (!GetSystemDirectoryW(systemDir, MAX_PATH)) {
        error = L"System32 not found.";
        return false;
    }
    std::wstring udwmPath = std::wstring(systemDir) + L"\\uDWM.dll";
    HMODULE udwm = LoadLibraryExW(udwmPath.c_str(), nullptr, DONT_RESOLVE_DLL_REFERENCES);
    if (!udwm) {
        error = L"Could not read uDWM.dll.";
        return false;
    }
    std::wstring index;
    if (!WgcPdbIndex(udwm, index)) {
        FreeLibrary(udwm);
        error = L"Windows symbol ID not found.";
        return false;
    }
    std::wstring symbols = installDir + L"\\symbols";
    std::wstring directory = symbols + L"\\" + index;
    if (!MakeDirectory(symbols) || !MakeDirectory(directory)) {
        FreeLibrary(udwm);
        error = L"Could not create the symbol cache.";
        return false;
    }
    std::wstring pdb = directory + L"\\uDWM.pdb";
    if (GetFileAttributesW(pdb.c_str()) == INVALID_FILE_ATTRIBUTES &&
        !DownloadPdb(index, pdb)) {
        FreeLibrary(udwm);
        error = L"Could not download Windows symbols.";
        return false;
    }
    HANDLE process = GetCurrentProcess();
    SymSetOptions(SYMOPT_DEFERRED_LOADS | SYMOPT_UNDNAME | SYMOPT_FAIL_CRITICAL_ERRORS);
    if (!SymInitializeW(process, directory.c_str(), FALSE)) {
        FreeLibrary(udwm);
        error = L"Could not read Windows symbols.";
        return false;
    }
    DWORD64 base = SymLoadModuleExW(process, nullptr, udwmPath.c_str(), nullptr,
                                     reinterpret_cast<DWORD64>(udwm), 0, nullptr, 0);
    SymbolResult found{};
    if (base) SymEnumSymbols(process, base, "*CProjectionBorderVisual*",
                             FindBorderSymbol, &found);
    SymCleanup(process);
    FreeLibrary(udwm);
    if (!base || found.address < base || found.address - base > 0xFFFFFFFFull) {
        error = L"Border function not found.";
        return false;
    }
    config = {};
    config.functionRva = static_cast<DWORD>(found.address - base);
    wcsncpy_s(config.pdbIndex, index.c_str(), _TRUNCATE);
    return true;
}
