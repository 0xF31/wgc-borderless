#pragma once

#include <windows.h>
#include <cstdint>
#include <cstring>
#include <string>

inline bool WgcInImage(size_t offset, size_t length, size_t imageSize) {
    return offset <= imageSize && length <= imageSize - offset;
}

// Read the RSDS identity from a PE image mapped with image section layout.
inline bool WgcPdbIndex(HMODULE module, std::wstring& index) {
    auto base = reinterpret_cast<const uint8_t*>(module);
    auto dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(base);
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew <= 0 || dos->e_lfanew > 4096)
        return false;
    auto nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(base + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE ||
        nt->OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC) return false;
    size_t imageSize = nt->OptionalHeader.SizeOfImage;
    const auto& dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_DEBUG];
    if (!WgcInImage(dir.VirtualAddress, dir.Size, imageSize) ||
        dir.Size < sizeof(IMAGE_DEBUG_DIRECTORY)) return false;
    auto entries = reinterpret_cast<const IMAGE_DEBUG_DIRECTORY*>(base + dir.VirtualAddress);
    size_t count = dir.Size / sizeof(IMAGE_DEBUG_DIRECTORY);
    for (size_t i = 0; i < count; ++i) {
        const auto& e = entries[i];
        if (e.Type != IMAGE_DEBUG_TYPE_CODEVIEW || e.SizeOfData < 24 ||
            !WgcInImage(e.AddressOfRawData, e.SizeOfData, imageSize)) continue;
        auto p = base + e.AddressOfRawData;
        if (memcmp(p, "RSDS", 4) != 0) continue;
        GUID guid{};
        DWORD age = 0;
        memcpy(&guid, p + 4, sizeof(guid));
        memcpy(&age, p + 20, sizeof(age));
        wchar_t value[64]{};
        swprintf_s(value,
            L"%08lX%04X%04X%02X%02X%02X%02X%02X%02X%02X%02X%X",
            guid.Data1, guid.Data2, guid.Data3,
            guid.Data4[0], guid.Data4[1], guid.Data4[2], guid.Data4[3],
            guid.Data4[4], guid.Data4[5], guid.Data4[6], guid.Data4[7], age);
        index = value;
        return true;
    }
    return false;
}
