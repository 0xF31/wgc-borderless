#pragma once

#include "hook_contract.h"
#include <string>

bool ApplyHook(const std::wstring& dll, const HookConfig& config,
               std::wstring& error);
