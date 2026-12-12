#pragma once

#include "continuous_playback.hpp"
#include "pre_eos_fixture.hpp"
#include "received_contract.hpp"

namespace windows_video::decode_fixture {

// The supervisor gives this process the sole read end of a synchronous,
// byte-mode anonymous pipe. Nothing else reads stdin. Peek before every
// bounded read, including the EOF check, so a stalled writer cannot hold
// the HWND thread inside ReadFile. No speculative next-unit reads.
class ReceivedPipe {
public:
    explicit ReceivedPipe(ShareDuration duration = ShareDuration::trial)
        : deadlines_(ReceivedDeadlines::Clock::now(), duration) {
        DWORD flags = 0;
        if (!input_ || input_ == INVALID_HANDLE_VALUE || GetFileType(input_) != FILE_TYPE_PIPE ||
            !GetNamedPipeInfo(input_, &flags, nullptr, nullptr, nullptr) ||
            (flags & PIPE_TYPE_MESSAGE)) {
            throw Failure{"received-requires-byte-pipe", Exit::usage};
        }
    }

    template<class Playback>
    auto reader(Playback* playback) {
        return [this, playback](BYTE* output, std::size_t size) {
            for (;;) {
                if (playback) {
                    playback->pump();
                }
                check_time();
                DWORD available = 0;
                if (!PeekNamedPipe(input_, nullptr, 0, nullptr, &available, nullptr)) {
                    const auto error = GetLastError();
                    if (error == ERROR_BROKEN_PIPE) {
                        return DWORD{0};
                    }
                    throw Failure{"received-peek", Exit::error, HRESULT_FROM_WIN32(error)};
                }
                if (!available) {
                    Sleep(1);
                    continue;
                }
                const auto request = static_cast<DWORD>(std::min<std::size_t>(size, available));
                DWORD count = 0;
                if (!ReadFile(input_, output, request, &count, nullptr)) {
                    throw Failure{"received-read", Exit::error, HRESULT_FROM_WIN32(GetLastError())};
                }
                check_time();
                if (count) {
                    deadlines_.progress(ReceivedDeadlines::Clock::now());
                    return count;
                }
                // A zero-byte write is not evidence that the writer closed.
            }
        };
    }

    PreEosInput reference() {
        auto read = reader<ContinuousPlayback>(nullptr);
        received_marker(read, "SIOVID01");
        std::array<BYTE, pre_eos_index_size> index;
        std::array<BYTE, pre_eos_stream_size> stream;
        received_exact(read, index.data(), index.size());
        received_exact(read, stream.data(), stream.size());
        return verify_pre_eos(index, stream);
    }

    ReceivedDeadlines::Clock::time_point deadline() const { return deadlines_.absolute(); }

private:
    void check_time() const {
        if (deadlines_.expired(ReceivedDeadlines::Clock::now())) {
            throw Failure{"received-timeout", Exit::error, HRESULT_FROM_WIN32(WAIT_TIMEOUT)};
        }
    }

    HANDLE input_ = GetStdHandle(STD_INPUT_HANDLE); // borrowed until process exit
    ReceivedDeadlines deadlines_;
};

} // namespace windows_video::decode_fixture
