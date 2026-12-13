#include "smoke-phases.hpp"

#include <algorithm>
#include <cassert>
#include <iostream>
#include <vector>

using namespace shell_smoke;

namespace {
struct MockShell {
    unsigned accessibility_code = 0;
    std::string_view bad_receipt;
    std::vector<std::string> calls;

    bool record(std::string_view message) {
        calls.emplace_back(message);
        return true;
    }

    bool discover() { return record("discover"); }
    bool marker(std::string_view marker) { return record("marker " + std::string(marker)); }
    bool visible_webview() { return record("webview"); }
    unsigned accessibility() { record("ax"); return accessibility_code; }
    void connection() { record("connection"); }
    void geometry() { record("geometry"); }
    void preview(bool playing) { record(playing ? "play" : "stop"); }
    void resize() { record("resize"); }
    void visibility(bool minimized) { record(minimized ? "minimize" : "restore"); }
    bool private_title(std::string_view phase) { return record("title " + std::string(phase)); }
    void diagnostics(std::string_view phase) { record("diagnostics " + std::string(phase)); }
    void close() { record("close"); }
    bool receipt(std::string_view marker, std::string_view value) {
        record("receipt " + std::string(marker) + " " + std::string(value));
        return marker != bad_receipt;
    }
};

Result run(Mode mode, MockShell& shell) {
    return exercise(mode, shell, [](auto check, auto interval, auto deadline, const char*) {
        assert(interval > 0ms && deadline > std::chrono::steady_clock::now());
        assert(check());
    });
}

void expect_failure(Mode mode, MockShell& shell, std::string_view message) {
    try {
        run(mode, shell);
    } catch (const std::runtime_error& error) {
        assert(error.what() == message);
        return;
    }
    throw std::runtime_error("Expected a failed smoke phase.");
}
} // namespace

int main() {
    const std::vector<std::string> connection_calls{"discover", "ax", "connection", "close"};
    MockShell connection;
    assert(run(Mode::connection, connection).status == 0);
    assert(connection.calls == connection_calls);
    connection.calls.clear();
    connection.accessibility_code = 20;
    assert(run(Mode::connection, connection).status == 78);
    assert(connection.calls == connection_calls);
    connection.calls.clear();
    connection.accessibility_code = 22;
    expect_failure(Mode::connection, connection,
                   "Scoped accessibility probe failed or did not match the native connection page.");
    assert(connection.calls == connection_calls);

    MockShell geometry;
    assert(run(Mode::layout, geometry).status == 0);
    assert((geometry.calls == std::vector<std::string>{
        "discover", "marker tauri-layout-receipt", "ax", "geometry", "marker tauri-native-intent-receipt", "close",
        "receipt tauri-layout-receipt PASS hosted Tauri split layout initial-resized-minimized-restored",
        "receipt tauri-native-intent-receipt PASS native menu intent start-busy-stop-idle-start-stop",
    }));

    MockShell media;
    assert(run(Mode::media, media).status == 0);
    const auto close = std::find(media.calls.begin(), media.calls.end(), "close");
    assert(close != media.calls.end());
    assert((std::vector<std::string>(media.calls.begin(), close) == std::vector<std::string>{
        "discover", "ax", "play", "marker media-worker-pending", "stop", "marker media-pending-stopped",
        "play", "marker media-pending-restart-denied", "marker media-stale-joined", "play",
        "marker media-first-painted", "stop", "marker media-stopped", "play", "marker media-restart-first",
        "resize", "marker media-resized", "minimize", "marker media-minimized", "restore",
        "marker media-restored", "marker media-completed", "play", "marker media-setup-failed",
        "play", "marker media-close-active",
    }));
    assert(media.calls.end() - close == 15);
    assert(media.calls.back() == "receipt media-closed worker_joined=1 cache_released=1 timer_disarmed=1");
    media.bad_receipt = "media-closed";
    expect_failure(Mode::media, media, "Invalid fixed-media close receipt.");

    MockShell private_preview;
    assert(run(Mode::private_preview, private_preview).status == 0);
    assert((private_preview.calls == std::vector<std::string>{
        "discover", "webview", "ax", "title ready", "diagnostics Idle", "play", "title playing",
        "stop", "title stopped", "diagnostics Stopped", "play", "title complete",
        "diagnostics Complete", "play", "title playing", "diagnostics Playing", "close",
    }));

    const std::vector<std::string> status_calls{"discover", "webview", "ax", "close"};
    MockShell status;
    assert(run(Mode::status, status).status == 0);
    assert(status.calls == status_calls);
    status.calls.clear();
    status.accessibility_code = 39;
    expect_failure(Mode::status, status, "Owned WebView2 audit did not receive both exact finite statuses.");
    assert(status.calls == status_calls);
    std::cout << "Mocked shell phases passed for all five modes.\n";
}
