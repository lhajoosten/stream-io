#pragma once

#include "live_contract.hpp"
#include "player_contract.hpp"

#include <chrono>
#include <cwchar>

namespace windows_video::decode_fixture::live {

// Keep a repaintable frame only while it is current. Incoming source ticks
// can advance during decoder buffering. The independent laptop clock also
// covers a silent pipe with no newer ticks. Neither condition ends the trial.
struct Picture {
    using Time = std::chrono::steady_clock::time_point;
    static constexpr auto lifetime = std::chrono::milliseconds(500);
    bool visible = false;
    std::uint32_t tick = 0;
    Time resumed = Time::min();
    Time expires{};

    void restore(Time now) noexcept {
        visible = false;
        resumed = now;
    }

    // A native move loop or staging read can pump messages between decode
    // and presentation. Never restart a late picture's lifetime on return.
    bool show(std::uint32_t id, Time decoded, Time now) noexcept {
        if (decoded < resumed || now >= decoded + lifetime) {
            return false;
        }
        visible = true;
        tick = id;
        expires = decoded + lifetime;
        return true;
    }

    bool expire(std::uint32_t latest, Time now) noexcept {
        if (visible && (obsolete(tick, latest) || now >= expires)) {
            visible = false;
            return true;
        }
        return false;
    }
};

// Use the message font's actual requested height as well as monitor DPI
// so enlarged text grows the targets and minimum track size together.
// On a small work area keep the whole bar reachable.
constexpr unsigned control_scale(unsigned dpi, int font_height, player::Bounds work) {
    using namespace player;
    const auto fit_x = static_cast<std::int64_t>(work.width()) * base_dpi / minimum_width;
    const auto fit_y = static_cast<std::int64_t>(work.height()) * base_dpi / minimum_height;
    const auto text = static_cast<std::int64_t>(font_height) * base_dpi / 12;
    return static_cast<unsigned>(std::max<std::int64_t>(base_dpi,
        std::min({fit_x, fit_y, std::max<std::int64_t>(dpi, text)})));
}

// The header announces the requested bitrate, not the achieved bitrate.
// The checked SPS and decoded surface establish the picture format.
struct Panel {
    wchar_t text[384]{};

    bool format(const Stream& stream, const Progress& progress, bool diagnostics,
                bool picture, player::Sizing sizing = player::Sizing::fit,
                unsigned monitor_hz = 0) noexcept {
        constexpr auto size = sizeof(text) / sizeof(*text);
        const auto name = stream.accepted_preset(stream.bitrate);
        if (!name) {
            return false;
        }
        const auto view = sizing == player::Sizing::fit ? L"View: Fit" :
            sizing == player::Sizing::one_to_one ? L"View: 1:1" :
            L"View: Fit until there is room for 1:1";
        int used;
        const bool display = is_display(stream.source_kind);
        const auto capabilities = display
            ? L"Shared display. Check session controls for other permissions."
            : L"Video only. Mute and remote input unavailable.";
        if (!picture) {
            used = std::swprintf(text, size, L"%ls\nWaiting for video\n%ls", view,
                diagnostics ? L"Diagnostics need a current picture." : capabilities);
        } else if (diagnostics) {
            wchar_t monitor[64] = L"Windows display mode unknown\n";
            if (monitor_hz && std::swprintf(monitor, 64, L"Windows display mode %u Hz\n",
                    monitor_hz) < 0) {
                return false;
            }
            wchar_t sources[64]{};
            if (display && std::swprintf(sources, 64, L"Captures %zu   Refreshes %zu\n",
                    stream.count - stream.refreshes, stream.refreshes) < 0) {
                return false;
            }
            used = std::swprintf(text, size,
                L"%ls\n%ls%lsReceived %zu   %ls %zu\n"
                L"%ls %zu   Hidden %zu   Skipped %zu\n"
                L"Source skips %zu   Superseded %zu\n"
                L"Pending %zu   Peak %zu\n"
                L"%zu KiB received   Display FPS unknown",
                view, pattern_rate == 120 ? monitor : L"", sources, stream.count,
                display ? L"Decoded" : L"Verified", progress.decoded,
                stream.source_kind == Source::synthetic_d3d11 ? L"DXGI accepts" : L"GDI paints",
                progress.accepted, progress.hidden, progress.skipped,
                stream.gaps, progress.superseded, progress.submitted - progress.decoded,
                progress.peak, stream.payload_bytes / 1024);
        } else {
            used = std::swprintf(text, size,
                L"%ls\nH.264 Main   %d × %d\n"
                L"%ls   %u Mbps requested\n%ls",
                view, pattern_width, pattern_height, name,
                static_cast<unsigned>(stream.bitrate / 1'000'000), capabilities);
        }
        if (used < 0 || static_cast<std::size_t>(used) >= size) {
            return false;
        }
        const auto remaining = size - static_cast<std::size_t>(used);
        const int tail = std::swprintf(text + used, remaining,
            L"\nDisconnect ends streaming and leaves the game open.");
        return tail > 0 && static_cast<std::size_t>(tail) < remaining;
    }
};

} // namespace windows_video::decode_fixture::live
