#pragma once

#include <chrono>
#include <stdexcept>
#include <string>
#include <string_view>

namespace shell_smoke {
using namespace std::chrono_literals;

enum class Mode { connection, layout, media, private_preview, status };

inline void require_phase(bool condition, const char* message) {
    if (!condition) throw std::runtime_error(message);
}

struct MediaStep {
    std::string_view action;
    std::string_view marker;
    std::string_view receipt;
};

inline constexpr MediaStep media_steps[] = {
    {"play", "media-worker-pending", "synthetic_worker_pending=1 paints=0"},
    {"stop", "media-pending-stopped", "worker_pending_during_stop=1 paints=0"},
    {"play", "media-pending-restart-denied", "restart_denied=1 worker_pending=1"},
    {"", "media-stale-joined", "worker_joined=1 stale_discarded=1 paints=0 restart_available=1"},
    {"play", "media-first-painted", "native_first_paint=1 pts=0"},
    {"stop", "media-stopped", "stopped=1 pane_released=1"},
    {"play", "media-restart-first", "native_restart_first=1 pts=0"},
    {"resize", "media-resized", "native_resized_split=1 paints=1"},
    {"minimize", "media-minimized", "native_minimized=1 paints=1"},
    {"restore", "media-restored", "native_restored_split=1 paints_before_resume=1"},
    {"", "media-completed", "fresh_paints=4 ordered_pts=0,333333,666666,1000000 pane_released=1"},
    {"play", "media-setup-failed", "setup_failed_after_attach=1 paints=0 pane_released=1"},
    {"play", "media-close-active", "native_active_at_close=1 pts=0"},
};

inline constexpr std::string_view layout_marker = "tauri-layout-receipt";
inline constexpr std::string_view layout_receipt = "PASS hosted Tauri split layout initial-resized-minimized-restored";
inline constexpr std::string_view intent_marker = "tauri-native-intent-receipt";
inline constexpr std::string_view intent_receipt = "PASS native menu intent start-busy-stop-idle-start-stop";

struct Result {
    const char* evidence;
    int status = 0;
};

template<class Shell, class Wait>
Result exercise(Mode mode, Shell& shell, Wait&& wait) {
    using Clock = std::chrono::steady_clock;
    const auto startup = Clock::now() + 20s;
    wait([&] { return shell.discover(); }, 250ms, startup,
         "Verified shell did not create an owned window before the deadline.");
    if (mode == Mode::layout) {
        wait([&] { return shell.marker(layout_marker); }, 100ms, startup,
             "Geometry did not reach restored-layout verification before the startup deadline.");
    }
    if (mode == Mode::private_preview || mode == Mode::status) {
        wait([&] { return shell.visible_webview(); }, 100ms, Clock::now() + 45s,
             "WebView child did not become visible within 45 seconds.");
    }

    const auto accessibility = shell.accessibility();
    const auto wait_marker = [&](std::string_view marker, auto budget, const std::string& error) {
        wait([&] { return shell.marker(marker); }, 100ms, Clock::now() + budget, error.c_str());
    };

    switch (mode) {
    case Mode::connection:
        shell.connection();
        break;
    case Mode::layout:
        require_phase(accessibility == 0, "Native intent probe requires the bundled connection instructions.");
        shell.geometry();
        wait_marker(intent_marker, 5s, "Expected the fixed owned native menu intent receipt.");
        break;
    case Mode::media:
        require_phase(accessibility == 0, "Media probe requires the bundled connection instructions.");
        for (const auto& step : media_steps) {
            if (step.action == "play" || step.action == "stop") shell.preview(step.action == "play");
            if (step.action == "resize") shell.resize();
            if (step.action == "minimize" || step.action == "restore") shell.visibility(step.action == "minimize");
            wait_marker(step.marker, 8s, "Owned fixed-media step did not finish: " + std::string(step.marker) + ".");
        }
        break;
    case Mode::private_preview: {
        require_phase(accessibility == 0, "Private preview requires the bundled connection instructions.");
        const auto title = [&](std::string_view phase) {
            wait([&] { return shell.private_title(phase); }, 50ms, Clock::now() + 6s,
                 "Private preview did not publish the expected finite native status.");
        };
        title("ready");
        shell.diagnostics("Idle");
        shell.preview(true);
        title("playing");
        shell.preview(false);
        title("stopped");
        shell.diagnostics("Stopped");
        shell.preview(true);
        title("complete");
        shell.diagnostics("Complete");
        shell.preview(true);
        title("playing");
        shell.diagnostics("Playing");
        break;
    }
    case Mode::status:
        break;
    }

    shell.close();
    switch (mode) {
    case Mode::connection:
        if (accessibility == 20) {
            return {"NOT RUN: owned shell closed, but WebView2 document accessibility was unavailable", 78};
        }
        require_phase(accessibility == 0,
                      "Scoped accessibility probe failed or did not match the native connection page.");
        return {"PASS: exact release PE opened the bundled connection instructions, reported missing local pairing and closed normally"};
    case Mode::layout:
        require_phase(shell.receipt(layout_marker, layout_receipt), "Geometry probe lacked the fixed native layout receipt.");
        require_phase(shell.receipt(intent_marker, intent_receipt), "Unexpected owned native intent receipt.");
        return {"PASS: split layout initial-resized-minimized-restored, bundled connection instructions, verified native menu intents, and natural close"};
    case Mode::media:
        for (const auto& step : media_steps) {
            require_phase(shell.receipt(step.marker, step.receipt), "Invalid owned fixed-media receipt.");
        }
        require_phase(shell.receipt("media-closed", "worker_joined=1 cache_released=1 timer_disarmed=1"),
                      "Invalid fixed-media close receipt.");
        return {"PASS: fixed-media pending stop/stale join, setup failure with zero paints, active resize/minimize/restore, ordered restart and active close"};
    case Mode::private_preview:
        return {"PASS: private normal app binary played, stopped and completed a fixed native restart, with read-only Diagnostics, four software markers, reset and close while active"};
    case Mode::status:
        require_phase(accessibility == 0, "Owned WebView2 audit did not receive both exact finite statuses.");
        return {"PASS: one-way WebView2 status delivered exact main audit Ready and Playing, with regular close"};
    }
    throw std::runtime_error("Unexpected shell proof mode.");
}
} // namespace shell_smoke
