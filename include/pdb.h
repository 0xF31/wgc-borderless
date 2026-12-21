#pragma once

#include "hook_contract.h"
#include <string>

bool PrepareHookConfig(const std::wstring& installDir, HookConfig& config,
                       std::wstring& error);
