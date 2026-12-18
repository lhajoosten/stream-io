#pragma once

#include "desktop_trace.hpp"
#include <windows.h>

namespace windows_video::desktop_trace {

// Installed shares alone request local diagnostics. A missing, unsupported
// or full supervisor pipe must never block a codec or fail playback.
inline Sink supervisor_sink() noexcept {
    wchar_t marker[2]{};
    const auto pipe = GetStdHandle(STD_ERROR_HANDLE);
    DWORD mode = PIPE_READMODE_BYTE | PIPE_NOWAIT;
    if (GetEnvironmentVariableW(L"STREAM_IO_DESKTOP_TRACE", marker, 2) != 1 ||
        marker[0] != L'1' || !pipe || pipe == INVALID_HANDLE_VALUE ||
        GetFileType(pipe) != FILE_TYPE_PIPE ||
        !SetNamedPipeHandleState(pipe, &mode, nullptr, nullptr)) {
        return nullptr;
    }
    return [](const char* row, unsigned size) noexcept {
        DWORD written = 0;
        return WriteFile(GetStdHandle(STD_ERROR_HANDLE), row, size, &written, nullptr) &&
               written == size;
    };
}

} // namespace windows_video::desktop_trace
