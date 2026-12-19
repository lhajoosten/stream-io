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

// Same source at 120 Hz, levels 5.2 and 6.0 respectively.
const auto qhd120 = "\0\0\0\1\x67\x4d\x40\x34\xd9\0\x28\0\xb5\xb0\x11"
                    "\0\0\3\0\1\0\0\3\0\xf0\x0f\x18\x32\x48"
                    "\0\0\0\1\x68\xeb\xc3\xcb\x20\0\0\1\x65\xb8"s;
const auto wide120 = "\0\0\0\1\x67\x4d\x40\x3c\xd9\0\x2d\0\xc9\xb0\x11"
                     "\0\0\3\0\1\0\0\3\0\xf0\x0f\x08\x04\x24\x80"
                     "\0\0\0\1\x68\xeb\xc3\xcb\x20\0\0\1\x65\xb8"s;
const auto tall120 = "\0\0\0\1\x67\x4d\x40\x3c\xd9\0\x2d\0\xe3\xf9\x70\x11"
                     "\0\0\3\0\1\0\0\3\0\xf0\x0f\x08\x04\x24\x80"
                     "\0\0\0\1\x68\xeb\xc3\xcb\x20\0\0\1\x65\xb8"s;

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
#ifdef STREAM_IO_DESKTOP_120
constexpr int h = STREAM_IO_DESKTOP_120;
constexpr int w = h == 1440 ? 2560 : 2880;
constexpr unsigned fps = 120;
constexpr unsigned mbps = 60;
const auto& active = h == 1440 ? qhd120 : h == 1600 ? wide120 : tall120;
static_assert(live::h264_level == (h == 1440 ? 52 : 60));
#else
constexpr int w = experimental ? 2560 : 1920;
constexpr int h = experimental ? 1440 : 1080;
constexpr unsigned fps = 60;
constexpr unsigned mbps = 8;
const auto& active = experimental ? qhd : hd;
static_assert(live::h264_level == (experimental ? 51 : 42));
#endif
static_assert(pattern_width == w && pattern_height == h && pattern_rate == fps);
static_assert(live::tick_limit == fps * 15 && session_ticks == fps * 3900);
static_assert(live::pts_100ns(1) == 10'000'000 / fps &&
              live::pts_100ns(session_ticks) == 39'000'000'000ULL);
static_assert(!live::obsolete(0, fps / 10) && live::obsolete(0, fps / 10 + 1));
static_assert(live::byte_limit == 1'048'576);

void require(bool ok, const char* message) {
    if (!ok) throw std::runtime_error(message);
}

void check_launch() {
    for (const auto* command : {"--live-display", "--live-display-session"}) {
        const char* args[] = {"decode", command, "0", "--mbps", "120", "--mbps", "240"};
        const auto plain = live::parse_launch(3, args);
        require(plain && plain->target_bitrate == pattern_bitrate &&
                plain->source == live::parse_source(command), "default display launch");
        for (auto value : {"120", "240"}) {
            args[4] = value;
            const auto selected = live::parse_launch(5, args);
            require(selected && selected->source == plain->source &&
                    selected->target_bitrate == (value[0] == '1' ? 120'000'000u : 240'000'000u),
                    "display override");
        }
        require(!live::parse_launch(4, args) && !live::parse_launch(6, args) &&
                !live::parse_launch(7, args), "trailing arguments");
        for (auto invalid : {"", "8", "60", "0120", "120 ", "+240", "240.0", "241"}) {
            args[4] = invalid;
            require(!live::parse_launch(5, args), "noncanonical bitrate");
        }
        args[4] = "120";
        args[3] = "--Mbps";
        require(!live::parse_launch(5, args), "invalid flag");
    }
    for (const auto* command : {"--live-synthetic", "--live-synthetic-d3d11", "--probe"}) {
        const char* args[] = {"decode", command, "0", "--mbps", "120"};
        require(!live::parse_launch(5, args), "override escaped display mode");
    }
}

void check_access_units() {
    auto other = h == 1600 ? tall120 : h == 1800 ? wide120 : experimental ? hd : qhd;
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
        require(!valid(bad), "wrong level");
        bad = active;
        bad[h == 1800 ? 25 : 24] = static_cast<char>(fps == 120 ? 120 : 240);
        require(!valid(bad), "wrong VUI timing");
        if constexpr (h == 1800) {
            bad = active;
            bad[14] ^= 0x40;
            require(!valid(bad), "wrong crop amount");
        }
    }
    static_assert(live::display_level(false) == live::h264_level);
    static_assert(live::display_level(true) == (experimental ? live::h264_level : 51));
    bad = active;
    bad[7] = 42;
    for (bool first : {true, false}) {
        AnnexBMarkers markers;
        require(!live::check_picture(bad, first, markers, true), "override accepted low level");
    }
    // Additional I slices beginning at the final macroblock and one past.
    const auto prefix = active + "\0\0\1\x65"s;
    const auto final_slice = h == 1800 ? "\0\x02\x7b\xa3\xc0"s :
        h == 1600 ? "\0\x02\x32\x83\xc0"s : experimental ? "\0\x07\x08\x0f"s : "\0\x0f\xf0\x3c"s;
    const auto outside = h == 1800 ? "\0\x02\x7b\xab\xc0"s :
        h == 1600 ? "\0\x02\x32\x8b\xc0"s : experimental ? "\0\x07\x08\x2f"s : "\0\x0f\xf0\xbc"s;
    require(valid(prefix + final_slice) && !valid(prefix + outside), "slice bounds");
}

void check_pipe() {
    const auto accepts = [](const std::string& picture, live::Source mode,
                            unsigned rate, std::uint32_t last_tick, unsigned selected = mbps,
                            unsigned final_rate = 0, std::uint64_t last_source = 0) {
        std::string wire;
        const auto append = [&](std::uint64_t value, unsigned count) {
            while (count) wire += static_cast<char>(value >> (8 * --count));
        };
        // One second idle, then a new acquisition on each of two ticks.
        const auto stamp = [](unsigned tick) { return 100 + tick * 1'000'000ULL / fps; };
        for (unsigned tick = 0; tick < fps + 2; ++tick) {
            wire += "SIO1";
            const auto id = tick == fps + 1 ? last_tick : tick;
            append(id, 4);
            append((tick == fps + 1 && final_rate ? final_rate : rate) * 1'000'000, 4);
            const auto source = tick == fps + 1 && last_source ? last_source : stamp(id < fps ? 0 : id);
            append(source, 8);
            append(std::max(stamp(id) + 1, source), 8);
            append(picture.size(), 4);
            wire += picture;
        }
        wire += "END1";
        append(fps + 2, 4);
        std::string_view remaining(wire);
        auto read = [&](std::uint8_t* output, std::size_t count) {
            const auto n = std::min(count, remaining.size());
            std::memcpy(output, remaining.data(), n);
            remaining.remove_prefix(n);
            return n;
        };
        live::Stream stream(mode, selected * 1'000'000);
        try {
            live::Progress progress;
            live::Picture visible;
            while (stream.next(read)) {
                if (!stream.idr) return false;
                const auto now = live::Picture::Time{} + std::chrono::microseconds(stream.encoded);
                if (visible.expire(stream.tick, now) != (stream.tick > fps + 1)) return false;
                progress.submit(stream.tick);
                const auto tick = progress.expected(live::pts_100ns(stream.tick));
                if (!visible.show(tick, now, now)) return false;
                progress.verified(live::Presentation::accepted, false);
            }
            live::Panel panel;
            return progress.complete(stream) && progress.accepted == fps + 2 &&
                visible.expire(stream.tick, visible.expires) &&
                panel.format(stream, progress, true, true) &&
                std::wstring_view(panel.text).find(
                    fps == 120 ? L"Captures 3   Refreshes 119" : L"Captures 3   Refreshes 59") !=
                    std::wstring_view::npos;
        } catch (const ReceivedMismatch&) {
            return false;
        }
    };
    struct DurationCase { const char* command; live::Source source; unsigned seconds; };
    for (const auto& test : {DurationCase{"--live-display-1m", live::Source::display_1m, 60},
                             DurationCase{"--live-display-5m", live::Source::display_5m, 300},
                             DurationCase{"--live-display-15m", live::Source::display_15m, 900},
                             DurationCase{"--live-display-60m", live::Source::display_60m, 3600}}) {
        const char* args[] = {"exe", test.command, "0", "--mbps", "240"};
        const auto launch = live::parse_launch(5, args);
        require(launch && launch->source == test.source && launch->target_bitrate == 240'000'000 &&
                duration_seconds(live::duration(test.source)) == test.seconds &&
                std::wstring_view(live::window_title(test.source)).find(std::to_wstring(test.seconds / 60)) != std::wstring_view::npos,
                "duration launch or title");
        const std::wstring_view title(live::window_title(test.source));
        if constexpr (fps == 120) {
            require(title.find(L"experimental 120 fps requested") != title.npos, "missing 120 fps title cue");
        } else if constexpr (experimental) {
            require(title.find(L"experimental 1440p") != title.npos, "missing 1440p title cue");
        } else {
            require(title.find(L"experimental") == title.npos, "unexpected experimental title cue");
        }
        ReceivedDeadlines deadlines(ReceivedDeadlines::Clock::time_point{}, live::duration(test.source));
        deadlines.progress(ReceivedDeadlines::Clock::time_point{});
        require(deadlines.absolute() == ReceivedDeadlines::Clock::time_point{} + std::chrono::seconds(test.seconds + 15), "duration deadline");
    }
    require(!live::parse_source("--live-display-01m") && !live::parse_source("--live-display-65m"), "invalid duration mode");
    for (auto mode : {live::Source::display, live::Source::display_session, live::Source::display_1m,
                      live::Source::display_5m, live::Source::display_15m, live::Source::display_60m}) {
        const auto limit = fps * duration_seconds(live::duration(mode));
        require(accepts(active, mode, mbps, fps + 1) &&
                accepts(active, mode, mbps, limit - 1) && !accepts(active, mode, mbps, limit) &&
                !accepts(experimental ? hd : qhd, mode, mbps, fps + 1) &&
                !accepts(active, mode, fps == 120 ? 8 : 60, fps + 1) &&
                !accepts(active, mode, 12, fps + 1) && !accepts(active, mode, 5, fps + 1),
                "desktop pipe profile");

        if (live::duration(mode) != ShareDuration::trial) {
            const auto span_end = 100 + duration_seconds(live::duration(mode)) * 1'000'000ULL;
            require(accepts(active, mode, mbps, limit - 1, mbps, 0, span_end) &&
                    !accepts(active, mode, mbps, limit - 1, mbps, 0, span_end + 1),
                    "source span boundary");
        }
        auto high = active;
        if constexpr (h == 1080) high[7] = 51;
        for (unsigned selected : {120u, 240u}) {
            const unsigned other = selected == 120 ? 240 : 120;
            require(accepts(high, mode, selected, limit - 1, selected) &&
                    !accepts(active, mode, mbps, fps + 1, selected) &&
                    !accepts(high, mode, selected, fps + 1) &&
                    !accepts(high, mode, other, fps + 1, selected) &&
                    !accepts(high, mode, selected, fps + 1, selected, other),
                    "override must match launch on every frame");
            if constexpr (h == 1080) {
                require(!accepts(active, mode, selected, fps + 1, selected),
                        "1080p override must signal level 5.1");
            }
        }
        require(!accepts(high, mode, 119, fps + 1, 119), "unsupported override");
    }
    require(!accepts(active, live::Source::synthetic, 120, fps + 1),
            "synthetic accepted display override");
}

void check_surface() {
    using namespace present_reference;
    static_assert(width == w && visible_height == h &&
                  coded_height == (h == 1800 ? 1808 : experimental ? h : 1088));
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
            fit.picture.height() == (w == 2880 ? h : 1620) &&
            fit.picture.top == (w == 2880 ? (1800 - h) / 2 : 90), "Fit");
    state.one_to_one = true;
    require(state.layout(w - 1, h).sizing == Sizing::fit_down &&
            state.layout(w, h - 1).sizing == Sizing::fit_down, "small client");
    const auto exact = state.layout(2880, 1800);
    require(exact.sizing == Sizing::one_to_one && exact.picture.width() == w &&
            exact.picture.height() == h && exact.picture.left == (2880 - w) / 2 &&
            exact.picture.top == (1800 - h) / 2, "physical 1:1");
    live::Panel panel;
    live::Stream stream(live::Source::display);
    stream.bitrate = mbps * 1'000'000;
    const auto has = [&](const wchar_t* text) {
        return std::wstring_view(panel.text).find(text) != std::wstring_view::npos;
    };
    require(panel.format(stream, {}, false, true, exact.sizing) && has(L"View: 1:1") &&
            has(h == 1800 ? L"2880 × 1800" : h == 1600 ? L"2880 × 1600" :
                experimental ? L"2560 × 1440" : L"1920 × 1080"), "display status");
    for (unsigned rate : {120u, 240u}) {
        live::Stream selected(live::Source::display, rate * 1'000'000);
        selected.bitrate = selected.target_bitrate;
        require(panel.format(selected, {}, false, true) &&
                has(rate == 120 ? L"120 Mbps requested" : L"240 Mbps requested") &&
                has(fps == 120 ? L"120 fps requested" : L"60 fps requested") &&
                !has(L"Balanced"), "override display status");
        selected.bitrate = pattern_bitrate;
        require(!panel.format(selected, {}, false, true), "panel ignored mismatch");
    }
    if constexpr (fps == 120) {
        require(panel.format(stream, {}, false, true) && has(L"120 fps requested") && has(L"60 Mbps requested") &&
                panel.format(stream, {}, true, true, exact.sizing, 75) &&
                has(L"Windows display mode 75 Hz") && has(L"Display FPS unknown") &&
                panel.format(stream, {}, true, true) && has(L"Windows display mode unknown") &&
                panel.format(stream, {}, true, false) && !has(L"Windows display mode"),
                "requested versus monitor rate");
    }
}

} // namespace

int main() {
    check_launch();
    check_access_units();
    check_pipe();
    check_surface();
    check_view();
    std::cout << w << "x" << h << " at " << fps << " fps desktop SPS, NV12 and player profile passed\n";
}
