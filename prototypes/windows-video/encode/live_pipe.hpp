#pragma once

#include "../conversion/synthetic_nv12.hpp"
#include "live_stream.hpp"

#include <chrono>
#include <cstdio>

namespace windows_video::live {

// The supervisor owns the read end and provides synchronous byte-pipe stdout.
// Keep a non-inheritable duplicate for binary WriteFile and redirect CRT
// stdout before any DXGI or shared conversion diagnostics can run.
class Pipe {
public:
    explicit Pipe(EncodePreset preset, ShareDuration length = ShareDuration::trial)
        : stream_(preset, length) {
        const auto output = GetStdHandle(STD_OUTPUT_HANDLE);
        if (!output || output == INVALID_HANDLE_VALUE || GetFileType(output) != FILE_TYPE_PIPE) {
            throw Failure{"live-requires-byte-pipe", Exit::usage};
        }
        DWORD flags = 0;
        // A GENERIC_WRITE-only client can lack FILE_READ_ATTRIBUTES.
        if (GetNamedPipeInfo(output, &flags, nullptr, nullptr, nullptr)) {
            if (flags & PIPE_TYPE_MESSAGE) throw Failure{"live-requires-byte-pipe", Exit::usage};
        } else if (GetLastError() != ERROR_ACCESS_DENIED) {
            throw Failure{"live-pipe-info", Exit::error, HRESULT_FROM_WIN32(GetLastError())};
        }
        DWORD mode = PIPE_READMODE_BYTE | PIPE_NOWAIT;
        if (!SetNamedPipeHandleState(output, &mode, nullptr, nullptr)) {
            throw Failure{"live-pipe-mode", Exit::error, HRESULT_FROM_WIN32(GetLastError())};
        }
        const auto process = GetCurrentProcess();
        if (!DuplicateHandle(process, output, process, &handle_, 0, FALSE, DUPLICATE_SAME_ACCESS)) {
            throw Failure{"live-pipe-duplicate", Exit::error, HRESULT_FROM_WIN32(GetLastError())};
        }
        FILE* sink = nullptr;
        if (freopen_s(&sink, "NUL", "w", stdout) != 0) {
            CloseHandle(handle_);
            throw Failure{"live-redirect", Exit::error};
        }
    }

    Pipe(const Pipe&) = delete;
    Pipe& operator=(const Pipe&) = delete;
    ~Pipe() { CloseHandle(handle_); }

private:
    template <typename Wait, typename Check>
    auto writer(Wait wait, Check before_write) {
        const auto deadline = std::chrono::steady_clock::now() + std::chrono::seconds(1);
        return [this, deadline, wait, before_write](std::string_view bytes) {
            write_all(bytes, deadline, std::chrono::steady_clock::now,
                      [this](std::string_view remaining) {
                          DWORD written = 0;
                          if (!WriteFile(handle_, remaining.data(), static_cast<DWORD>(remaining.size()),
                                         &written, nullptr)) {
                              throw Failure{"live-write", Exit::error, HRESULT_FROM_WIN32(GetLastError())};
                          }
                          return written;
                      },
                      wait, before_write);
        };
    }

    HANDLE handle_ = nullptr;
    Stream stream_;

public:
    template <typename Wait, typename Check = Noop>
    void frame(std::uint32_t tick, std::uint64_t source, std::uint64_t encoded,
               std::string_view payload, Wait wait, Check before_write = {}) {
        stream_.frame(tick, source, encoded, payload, writer(wait, before_write));
    }

    template <typename Check = Noop>
    void finish(Check before_write = {}) { stream_.finish(writer([] { Sleep(1); }, before_write)); }
};

} // namespace windows_video::live
