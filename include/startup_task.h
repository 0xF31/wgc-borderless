#pragma once

#include <windows.h>
#include <string>

HRESULT RegisterStartupTask(const std::wstring& executable);
HRESULT RemoveStartupTask();
