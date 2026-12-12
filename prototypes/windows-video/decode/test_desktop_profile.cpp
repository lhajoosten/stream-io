#include "live_controls.hpp"

#include <iostream>
#include <stdexcept>
#include <string>

namespace {

using namespace windows_video;
using namespace windows_video::decode_fixture;
using namespace std::string_literals;

// SPS/PPS from libx264 progressive Main, black at 60 Hz with B frames
// disabled. Append only the IDR slice prefix consumed by our parser.
const auto hd = "\0\0\0\1\x67\x4d\x40\x2a\xd9\0\x78\x02\x27\xe5\xc0\x44"
                "\0\0\3\0\4\0\0\3\1\xe0\x3c\x60\xc9\x20"
                "\0\0\0\1\x68\xeb\xcc\xb2\0\0\1\x65\xb8"s;
const auto qhd = "\0\0\0\1\x67\x4d\x40\x33\xd9\0\x28\0\xb5\xb0\x11"
                 "\0\0\3\0\1\0\0\3\0\x78\x0f\x18\x32\x48"
                 "\0\0\0\1\x68\xeb\xcc\xb2\0\0\1\x65\xb8"s;

#ifdef STREAM_IO_DESKTOP_1440
constexpr bool experimental = true;
static_assert(!live::parse_source("--live-synthetic") &&
              !live::parse_source("--live-synthetic-d3d11"));
#else
constexpr bool experimental = false;
static_assert(live::parse_source("--live-synthetic") == live::Source::synthetic &&
              live::parse_source("--live-synthetic-d3d11") == live::Source::synthetic_d3d11);
#endif
static_assert(live::parse_source("--live-display") == live::Source::display &&
              live::parse_source("--live-display-session") == live::Source::display_session);
constexpr int w = experimental ? 2560 : 1920;
constexpr int h = experimental ? 1440 : 1080;
static_assert(pattern_width == w && pattern_height == h && pattern_rate == 60);
static_assert(live::h264_level == (experimental ? 51 : 42));

void require(bool ok, const char* message) {
    if (!ok) throw std::runtime_error(message);
}

void check_access_units() {
    const auto& active = experimental ? qhd : hd;
    auto other = experimental ? hd : qhd;
    other[7] = active[7]; // Same level, wrong coded dimensions.
    const auto valid = [](std::string_view bytes) {
        AnnexBMarkers markers;
        return live::check_picture(bytes, true, markers);
    };
    require(valid(active) && !valid(other), "coded dimensions");
    auto bad = active;
    bad[5] = 100;
    require(!valid(bad), "profile");
    bad = active;
    bad[12] ^= experimental ? 1 : 4;
    require(!valid(bad), "interlaced SPS");
    bad = active;
    bad[experimental ? 13 : 12] ^= experimental ? 0x40 : 1;
    require(!valid(bad), "crop flag");
    if constexpr (experimental) {
        bad = active;
        bad[7] = 42;
        require(!valid(bad), "wrong 1440p level");
    }
    // Additional I slices beginning at the final macroblock and one past.
    const auto prefix = active + "\0\0\1\x65"s;
    require(valid(prefix + (experimental ? "\0\x07\x08\x0f"s : "\0\x0f\xf0\x3c"s)) &&
            !valid(prefix + (experimental ? "\0\x07\x08\x2f"s : "\0\x0f\xf0\xbc"s)), "slice bounds");
}

void check_pipe() {
    const auto accepts = [](const std::string& picture, live::Source mode, unsigned mbps) {
        std::string wire;
        const auto append = [&](std::uint64_t value, unsigned count) {
            while (count) wire += static_cast<char>(value >> (8 * --count));
        };
        // One second idle, then a new acquisition on each of two ticks.
        const auto stamp = [](unsigned tick) { return 100 + tick * 1'000'000 / 60; };
        for (unsigned tick = 0; tick < 62; ++tick) {
            wire += "SIO1";
            append(tick, 4);
            append(mbps * 1'000'000, 4);
            append(stamp(tick < 60 ? 0 : tick), 8);
            append(stamp(tick) + 1, 8);
            append(picture.size(), 4);
            wire += picture;
        }
        wire += "END1";
        append(62, 4);
        std::string_view remaining(wire);
        auto read = [&](std::uint8_t* output, std::size_t count) {
            const auto n = std::min(count, remaining.size());
            std::memcpy(output, remaining.data(), n);
            remaining.remove_prefix(n);
            return n;
        };
        live::Stream stream(mode);
        try {
            live::Progress progress;
            live::Picture visible;
            while (stream.next(read)) {
                if (!stream.idr) return false;
                const auto now = live::Picture::Time{} + std::chrono::microseconds(stream.encoded);
                if (visible.expire(stream.tick, now)) return false;
                progress.submit(stream.tick);
                const auto tick = progress.expected(synthetic_pts(stream.tick));
                if (!visible.show(tick, now, now)) return false;
                progress.verified(live::Presentation::accepted, false);
            }
            live::Panel panel;
            return progress.complete(stream) && progress.accepted == 62 &&
                visible.expire(stream.tick, visible.expires) &&
                panel.format(stream, progress, true, true) &&
                std::wstring_view(panel.text).find(L"Captures 3   Refreshes 59") !=
                    std::wstring_view::npos;
        } catch (const ReceivedMismatch&) {
            return false;
        }
    };
    for (auto mode : {live::Source::display, live::Source::display_session}) {
        const auto& active = experimental ? qhd : hd;
        require(accepts(active, mode, 8) && !accepts(experimental ? hd : qhd, mode, 8) &&
                !accepts(active, mode, 12) && !accepts(active, mode, 5), "desktop pipe profile");
    }
}

void check_surface() {
    using namespace present_reference;
    static_assert(width == w && visible_height == h && coded_height == (experimental ? 1440 : 1088));
    static_assert(surface_size(w, h) && surface_size(w, coded_height));
    static_assert(!surface_size(w + 1, h) && !surface_size(w, h + 1) &&
                  !surface_size(experimental ? 1920 : 2560, experimental ? 1080 : 1440));
    static_assert(bgra_size == 4u * w * h);
    constexpr std::size_t pitch = w + 32;
    const auto size = nv12_span(pitch, coded_height);
    require(size == pitch * coded_height * 3 / 2 && !nv12_span(w - 1, h) &&
            !nv12_span(pitch, experimental ? 1088 : 1440), "map layout");
    std::vector<std::uint8_t> bytes(size, 128), pixels;
    bytes.front() = 16;
    bytes[(h - 1) * pitch + w - 1] = 235;
    require(!convert_rows(bytes.data(), size - 1, pitch, coded_height, pixels) &&
            convert_rows(bytes.data(), size, pitch, coded_height, pixels) &&
            pixels.size() == bgra_size && pixels.front() == 0 && pixels[bgra_size - 4] == 255,
            "NV12 pitch or visible extent");
}

void check_view() {
    using namespace player;
    WindowState state;
    const auto fit = state.layout(2880, 1800);
    require(fit.sizing == Sizing::fit && fit.picture.width() == 2880 &&
            fit.picture.height() == 1620 && fit.picture.top == 90, "Fit");
    state.one_to_one = true;
    require(state.layout(w - 1, h).sizing == Sizing::fit_down &&
            state.layout(w, h - 1).sizing == Sizing::fit_down, "small client");
    const auto exact = state.layout(2880, 1800);
    require(exact.sizing == Sizing::one_to_one && exact.picture.width() == w &&
            exact.picture.height() == h && exact.picture.left == (experimental ? 160 : 480) &&
            exact.picture.top == (experimental ? 180 : 360), "physical 1:1");
    live::Panel panel;
    live::Stream stream(live::Source::display);
    stream.bitrate = 8'000'000;
    require(panel.format(stream, {}, false, true, exact.sizing) &&
            std::wstring_view(panel.text).find(experimental ? L"2560 × 1440" : L"1920 × 1080") !=
                std::wstring_view::npos, "display status");
}

} // namespace

int main() {
    check_access_units();
    check_pipe();
    check_surface();
    check_view();
    std::cout << w << "x" << h << " desktop SPS, NV12 and player profile passed\n";
}
