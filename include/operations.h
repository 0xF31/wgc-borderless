#pragma once

#include <string>

struct OperationResult {
    bool success;
    std::wstring message;
};

OperationResult Install();
OperationResult Uninstall();
OperationResult Background();
