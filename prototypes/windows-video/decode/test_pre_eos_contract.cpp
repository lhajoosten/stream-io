#include "continuous_contract.hpp"
#include "live_controls.hpp"
#include "received_contract.hpp"

#include <cstdlib>
#include <iostream>
#include <limits>
#include <string_view>

namespace {

using namespace windows_video;
using namespace windows_video::decode_fixture;

void expect(bool condition, const char* message) {
    if (!condition) {
        throw std::runtime_error(message);
    }
}

template <typename Error, typename Work>
void rejects(Work work) {
    try {
        work();
    } catch (const Error&) {
        return;
    }
    throw std::runtime_error("expected rejection");
}

Fixture synthetic_index() {
    // NAL envelope markers only; this does not assert codec decodability.
    const std::vector<char> idr{0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 1};
    const std::vector<char> p{0, 0, 1, 0x41, 1};
    Fixture fixture{"synthetic-60", 0, 60, 1, {}, {}};
    for (std::size_t tick = 0; tick < pre_eos_frame_count; ++tick) {
        const auto& unit = tick == 0 ? idr : p;
        const auto id = static_cast<std::uint64_t>(tick) + 1;
        fixture.frames.push_back({id, fixture.annex_b.size(), unit.size(),
                                  id, id, id, (id - 1) * 10'000'000 / 60});
        fixture.annex_b.insert(fixture.annex_b.end(), unit.begin(), unit.end());
    }
    return fixture;
}

void exercise_memory_validator() {
    auto input = synthetic_index();
    const auto index = format_fixture_index(input);
    auto verified = load_fixture_bytes(index, input.annex_b);
    require_pre_eos_index(verified);
    expect(verified.annex_b == input.annex_b && format_fixture_index(verified) == index,
           "validated pair changed");
    rejects<std::runtime_error>([&] { (void)load_fixture_bytes({}, input.annex_b); });
    rejects<std::runtime_error>([&] { (void)load_fixture_bytes(index, {}); });
    auto short_media = input.annex_b;
    short_media.pop_back();
    rejects<std::runtime_error>([&] { (void)load_fixture_bytes(index, short_media); });
    auto long_media = input.annex_b;
    long_media.push_back(1);
    rejects<std::runtime_error>([&] { (void)load_fixture_bytes(index, long_media); });

    verified.run_id = "other-fixture";
    rejects<std::runtime_error>([&] { require_pre_eos_index(verified); });
    verified.run_id = "synthetic-60";
    verified.frames.back().pts_100ns--;
    rejects<std::runtime_error>([&] { require_pre_eos_index(verified); });
    verified.frames.pop_back();
    rejects<std::runtime_error>([&] { require_pre_eos_index(verified); });
}

void exercise_received() {
    // Replace the Windows pipe with short reads from a synthetic wire image.
    const auto fixture = synthetic_index();
    std::string wire = "SIOVID01";
    auto append_be = [&](std::uint64_t value, int bytes) {
        while (bytes) {
            wire.push_back(static_cast<char>((value >> (8 * --bytes)) & 255));
        }
    };
    for (std::size_t i = 0; i < continuous_frames; ++i) {
        const auto& slot = fixture.frames[i % pre_eos_frame_count];
        wire += "AU01";
        append_be(i + 1, 4);
        append_be(i * 10'000'000 / 60, 8);
        append_be(slot.length, 4);
        wire.append(fixture.annex_b.data() + slot.offset, slot.length);
    }
    wire += "SIOEND01";
    auto consume = [&](std::string_view input) {
        auto read = [&](std::uint8_t* output, std::size_t size) {
            const auto count = std::min({size, input.size(), std::size_t{3}});
            std::memcpy(output, input.data(), count);
            input.remove_prefix(count);
            return count;
        };
        received_marker(read, "SIOVID01");
        for (std::size_t i = 0; i < continuous_frames; ++i) {
            const auto& slot = fixture.frames[i % pre_eos_frame_count];
            const auto* pinned = reinterpret_cast<const std::uint8_t*>(fixture.annex_b.data())
                                 + slot.offset;
            ReceivedUnit unit{};
            receive_unit(read, i, pinned, slot.length, unit);
            expect(std::memcmp(unit.data(), pinned, slot.length) == 0, "wrong received unit");
        }
        received_end(read);
    };
    consume(wire);
    // Wrong magic, record tag, ID (including duplicate), PTS, oversized
    // length, zero length, changed payload, and invalid authenticated end.
    const auto length = fixture.frames.front().length;
    auto corrupt_byte = [&](std::size_t offset, char value) {
        auto corrupt = wire;
        corrupt.at(offset) = value;
        rejects<ReceivedMismatch>([&] { consume(corrupt); });
    };
    corrupt_byte(0, 'X');
    corrupt_byte(8, 'X');
    corrupt_byte(15, 2);
    corrupt_byte(28 + length + 7, 1);
    corrupt_byte(16, 1);
    corrupt_byte(24, 1);
    corrupt_byte(27, 0);
    corrupt_byte(28, 1);
    corrupt_byte(wire.size() - 1, 'X');
    for (std::size_t size : std::array<std::size_t, 7>{
             0, 7, 8, 27, 28 + length - 1, wire.size() - 8, wire.size() - 1}) {
        rejects<ReceivedMismatch>([&] { consume(std::string_view(wire).substr(0, size)); });
    }
    rejects<ReceivedMismatch>([&] { consume(wire + "x"); });

    // A read error after the marker is never a clean EOF.
    auto failed_close = [](std::uint8_t* output, std::size_t size) -> std::size_t {
        if (size != 8) {
            throw std::runtime_error("pipe error");
        }
        std::memcpy(output, "SIOEND01", 8);
        return 8;
    };
    rejects<std::runtime_error>([&] { received_end(failed_close); });

    using namespace std::chrono_literals;
    const auto start = ReceivedDeadlines::Clock::time_point{};
    ReceivedDeadlines deadlines(start);
    expect(!deadlines.expired(start + 59s) && deadlines.expired(start + 60s),
           "initial approval timeout");
    deadlines.progress(start + 59s);
    expect(!deadlines.expired(start + 63s) && deadlines.expired(start + 64s),
           "inactivity timeout");
    for (int i = 1; i < 30; ++i) {
        deadlines.progress(start + 59s + std::chrono::seconds(i));
    }
    expect(!deadlines.expired(start + 88s) && deadlines.expired(start + 89s),
           "slow trickle advanced absolute deadline");

    ReceivedDeadlines session(start, ShareDuration::session);
    session.progress(start + 44s);
    expect(session.absolute() == start + 44s + 3915s &&
               !session.expired(start + 48s) && session.expired(start + 49s),
           "session idle or transfer budget");
    for (int i = 1; i < 3915; ++i) {
        session.progress(start + 44s + std::chrono::seconds(i));
    }
    expect(!session.expired(start + 44s + 3914s) && session.expired(start + 44s + 3915s),
           "traffic extended session deadline");
}

void exercise_early_output() {
    ReplayProgress progress(pre_eos_frame_count);
    for (std::size_t i = 0; i < 10; ++i) {
        progress.submitted_one();
    }
    rejects<std::logic_error>([&] { progress.begin_drain(); });
    rejects<std::logic_error>([&] { progress.verified_one(10); });
    progress.verified_one(0);
    rejects<std::logic_error>([&] { progress.verified_one(0); });
    expect(!progress.draining() && progress.early() == 1 &&
               progress.first_early_after_inputs() == 10,
           "verified early output did not retain its phase or input count");
    for (std::size_t i = 10; i < pre_eos_frame_count; ++i) {
        progress.submitted_one();
    }
    expect(progress.result() == ReplayResult::incomplete, "run completed before drain");
    progress.begin_drain();
    rejects<std::logic_error>([&] { progress.begin_drain(); });
    rejects<std::logic_error>([&] { progress.submitted_one(); });
    for (std::size_t i = 1; i < pre_eos_frame_count; ++i) {
        progress.verified_one(i);
    }
    expect(progress.verified() == 60 && progress.early() == 1 &&
               progress.result() == ReplayResult::pre_eos_output,
           "early output followed by a complete unique drain must qualify");
}

void exercise_drain_only(std::size_t count) {
    ReplayProgress progress(count);
    for (std::size_t i = 0; i < count; ++i) {
        progress.submitted_one();
    }
    progress.begin_drain();
    for (std::size_t i = 1; i < count; ++i) {
        progress.verified_one(i);
    }
    expect(progress.result() == ReplayResult::incomplete, "missing PTS should fail integrity");
    progress.verified_one(0);
    expect(progress.result() == ReplayResult::drain_only && progress.early() == 0,
           "a clean drain does not prove pre-EOS output");
}

void exercise_continuous() {
    rejects<std::logic_error>([] { ReplayProgress invalid(61); });
    rejects<std::logic_error>([] { ReplayProgress invalid(60, true); });
    ReplayProgress progress(continuous_frames, true);
    ContinuousStats stats;
    // Model a decoder that holds two frames until drain. Repeated local tick
    // 0 must never make the previous GOP's identity eligible again.
    for (std::size_t i = 0; i < continuous_frames; ++i) {
        expect(synthetic_pts(i) == (i / 60) * 10'000'000 + (i % 60) * 10'000'000 / 60,
               "PTS discontinuity");
        expect(ContinuousStats::can_submit(progress), "unexpected queue saturation");
        progress.submitted_one();
        stats.submitted(progress, synthetic_pts(i));
        if (i >= 2) {
            expect(!progress.eligible(i), "out of order output");
            progress.verified_one(i - 2);
            expect(!progress.eligible(i - 2), "duplicate output");
            stats.presented(progress, synthetic_pts(i));
        }
    }
    expect(synthetic_pts(continuous_frames) == 100'000'000 && progress.early() == 598 &&
               stats.pre_eos_blits == 598 && stats.peak_pending == 3 && !stats.within_limits(),
           "incorrect pre-EOS accounting");
    progress.begin_drain();
    for (std::size_t i = 598; i < 600; ++i) {
        progress.verified_one(i);
        stats.presented(progress, synthetic_pts(i + 2));
    }
    expect(progress.result() == ReplayResult::pre_eos_output && stats.blits == 600 &&
               stats.unfinished_gap(105'000'000) == 0 &&
               stats.pre_eos_blits == 598 && stats.within_limits() &&
               ContinuousStats::pending(progress) == 0 && !ContinuousStats::can_submit(progress),
           "incorrect drain accounting");
    rejects<std::logic_error>([&] { stats.presented(progress, stats.last_blit); });
    stats.cadence_outliers = 29;
    expect(stats.within_limits(), "permitted cadence variation");
    stats.cadence_outliers = 30;
    expect(!stats.within_limits(), "more than 5% cadence outliers");
}

void exercise_live_stream() {
    // Main-profile 1080p60 SPS/PPS from a synthetic libx264 color frame.
    // The test slices exercise prefixes only. No codec or hardware is modeled.
    const std::uint8_t first_bytes[]{
        0, 0, 0, 1, 0x67, 0x4d, 0x40, 0x2a, 0xd9, 0, 0x78, 2, 0x27, 0xe5, 0xc0, 0x44,
        0, 0, 3, 0, 4, 0, 0, 3, 1, 0xe0, 0x3c, 0x60, 0xc9, 0x20, 0, 0, 0, 1, 0x68,
        0xeb, 0xc3, 0xcb, 0x20, 0, 0, 1, 0x65, 0xb8
    };
    const std::string first(reinterpret_cast<const char*>(first_bytes), sizeof(first_bytes));
    const std::string p("\x00\x00\x01\x41\xe0", 5);
    const auto be = [](std::uint64_t value, int bytes = 4) {
        std::string result;
        while (bytes) {
            result.push_back(static_cast<char>((value >> (8 * --bytes)) & 255));
        }
        return result;
    };
    const auto unit = [&](std::uint32_t tick, const std::string& data, unsigned rate = 8'000'000) {
        return "SIO1" + be(tick) + be(rate) + be(100 + tick, 8) + be(101 + tick, 8)
               + be(data.size()) + data;
    };
    const auto parse = [](std::string_view wire, live::Source mode = live::Source::synthetic) {
        live::Stream stream(mode);
        auto read = [&](std::uint8_t* output, std::size_t size) {
            const auto count = std::min({wire.size(), size, std::size_t{2}});
            std::memcpy(output, wire.data(), count);
            wire.remove_prefix(count);
            return count;
        };
        while (stream.next(read)) {
            expect(stream.bytes.size() <= live::byte_limit && !stream.ended,
                   "unexpected live buffer or phase");
        }
        return stream;
    };
    const auto one = unit(0, first);
    const auto two = unit(899, p);
    const auto end = "END1" + be(2);
    const auto trial = one + two + end;
    const auto verified = parse(trial);
    expect(verified.ended && verified.count == 2 && verified.tick == 899 &&
               verified.gaps == 898 && verified.payload_bytes == first.size() + p.size() &&
               std::wstring_view(live::preset(verified.bitrate)) == L"Balanced",
           "live wire identity lost");
    constexpr auto gpu = live::Source::synthetic_d3d11;
    const auto motion = parse(trial, gpu);
    expect(live::parse_source("--live-synthetic-d3d11") == gpu &&
               !live::parse_source("--live-display-d3d11") &&
               !live::parse_source("--live-synthetic-d3d11 ") &&
               motion.source_kind == gpu && !live::is_display(gpu) &&
               motion.count == verified.count && motion.ended &&
               std::wstring_view(live::window_title(gpu)).find(L"D3D11") != std::wstring_view::npos,
           "opt-in GPU mode changed source or framing");
    const auto display = parse(trial, live::Source::display);
    expect(verified.source_kind == live::Source::synthetic &&
               display.source_kind == live::Source::display && display.ended &&
               display.tick == verified.tick && display.source == verified.source &&
               display.encoded == verified.encoded && display.gaps == verified.gaps,
           "display and synthetic framing drifted");
    for (const auto rate : {5'000'000u, 12'000'000u}) {
        rejects<ReceivedMismatch>([&] {
            parse(unit(0, first, rate) + "END1" + be(1), live::Source::display);
        });
    }
    constexpr auto session = live::Source::display_session;
    expect(live::parse_source("--live-display-session") == session &&
               live::parse_source("--live-display") == live::Source::display &&
               live::parse_source("--live-synthetic") == live::Source::synthetic &&
               !live::parse_source("--live-display-session ") &&
               !live::parse_source("--live-synthetic-session") &&
               std::wstring_view(live::window_title(session)).find(L"up to 65 minutes") !=
                   std::wstring_view::npos, "invented viewer scope or missing session label");
    const auto last = one + unit(233'999, p) + end;
    expect(parse(last, session).tick == 233'999, "long session lost final tick");
    rejects<ReceivedMismatch>([&] { parse(last, live::Source::display); });
    rejects<ReceivedMismatch>([&] { parse(last); });
    rejects<ReceivedMismatch>([&] { parse(one + unit(234'000, p) + end, session); });
    rejects<ReceivedMismatch>([&] { parse(unit(0, first, 5'000'000) + "END1" + be(1), session); });
    rejects<ReceivedMismatch>([&] { parse(one + unit(233'999, p) + "END1" + be(234'000), session); });

    auto late = unit(233'999, p);
    late.replace(12, 8, be(3'900'000'101, 8));
    late.replace(20, 8, be(3'901'000'100, 8));
    rejects<ReceivedMismatch>([&] { parse(one + late + end, session); });
    late.replace(12, 8, be(3'900'000'100, 8));
    expect(parse(one + late + end, session).ended, "permitted drain time rejected");

    // Reuse a single record at a time through the 65-minute range. Exercise
    // ring wrap, sequence, PTS and trailer count without keeping the stream.
    live::Stream extended(session);
    live::Progress decoded;
    const auto feed = [&](std::string_view packet) {
        auto read = [&](std::uint8_t* output, std::size_t size) {
            const auto count = std::min(packet.size(), size);
            std::memcpy(output, packet.data(), count);
            packet.remove_prefix(count);
            return count;
        };
        const auto frame = extended.next(read);
        expect(packet.empty(), "unconsumed session bytes");
        return frame;
    };
    for (std::uint32_t tick = 0; tick < session_ticks; ++tick) {
        expect(feed(unit(tick, tick ? p : first)) && extended.tick == tick,
               "session record or tick rejected");
        decoded.submit(tick);
        expect(decoded.expected(static_cast<std::int64_t>(synthetic_pts(tick))) == tick,
               "session PTS overflow");
        decoded.verified(live::Presentation::accepted, false);
    }
    expect(!feed("END1" + be(234'000)) && extended.ended && extended.count == 234'000 &&
               extended.tick == 233'999 && decoded.complete(extended) &&
               decoded.peak == 1 && decoded.accepted == 234'000 &&
               synthetic_pts(session_ticks) == 39'000'000'000ULL, "session drain or limits");
    expect(parse(unit(0, first, 5'000'000) + "END1" + be(1)).idr &&
               parse(unit(0, first, 12'000'000) + "END1" + be(1)).count == 1,
           "valid preset or single unit rejected");
    std::string maximum = one;
    for (unsigned tick = 1; tick < live::tick_limit; ++tick) {
        maximum += unit(tick, p);
    }
    expect(parse(maximum + "END1" + be(900)).count == 900, "full trial rejected");
    for (std::size_t length = 0; length < trial.size(); ++length) {
        rejects<ReceivedMismatch>([&] { parse(std::string_view(trial).substr(0, length)); });
    }
    for (const auto& bad : {
            "END1" + be(0), trial + "x", one + end, one + unit(900, p) + end,
            one + unit(0, p) + end, unit(1, first) + two + end,
            unit(0, first, 6'000'000) + two + end, one + unit(1, p, 5'000'000) + end,
            unit(0, p) + two + end, one + unit(1, p + p) + end,
            one + unit(1, std::string("\x00\x00\x01\x41\xa8", 5)) + end, // B
            one + unit(1, std::string("\x00\x00\x01\x41", 4)) + end,
            one + unit(1, p + std::string(64, '\0') + '\x01') + end,
            unit(0, "") + two + end,
            one + unit(1, std::string(live::byte_limit + 1, 'x')) + end}) {
        rejects<ReceivedMismatch>([&] { parse(bad); });
        rejects<ReceivedMismatch>([&] { parse(bad, live::Source::display); });
        rejects<ReceivedMismatch>([&] { parse(bad, gpu); });
    }
    for (auto offset : {0, 19, 32 + 5, 32 + 10, 32 + 25, 32 + 34, 32 + 42}) {
        auto bad = trial;
        bad[offset] ^= 0x10;
        rejects<ReceivedMismatch>([&] { parse(bad); });
        rejects<ReceivedMismatch>([&] { parse(bad, live::Source::display); });
        rejects<ReceivedMismatch>([&] { parse(bad, gpu); });
    }
    auto backward = unit(1, p);
    backward.replace(12, 8, be(99, 8));
    rejects<ReceivedMismatch>([&] { parse(one + backward + end); });

    expect(!live::obsolete(0, 6) && live::obsolete(0, 7) && !live::obsolete(899, 899),
           "obsolete threshold drifted");
    live::Progress progress;
    rejects<ReceivedMismatch>([&] { progress.expected(0); });
    progress.submit(0);
    progress.submit(899);
    rejects<ReceivedMismatch>([&] { progress.expected(synthetic_pts(899)); });
    expect(progress.expected(0) == 0, "missing first output");
    progress.verified(live::Presentation::hidden, false); // minimized
    rejects<ReceivedMismatch>([&] { progress.expected(0); });
    expect(progress.expected(synthetic_pts(899)) == 899, "source gap lost");
    progress.verified(live::Presentation::accepted, true);
    expect(progress.hidden == 1 && progress.accepted == 1 && !progress.complete(verified),
           "hidden or drain-only run credited");
    live::Progress restored;
    restored.submit(0);
    restored.verified(live::Presentation::accepted, false);
    restored.submit(899);
    restored.verified(live::Presentation::superseded, true);
    expect(restored.complete(verified) && restored.accepted == 1 && restored.superseded == 1,
           "failed to account for superseded picture");
    live::Progress full;
    for (unsigned i = 0; i < live::pending_limit; ++i) {
        full.submit(i);
    }
    rejects<ReceivedMismatch>([&] { full.submit(99); });
    for (unsigned i = 0; i < 50; ++i) {
        expect(full.expected(synthetic_pts(i)) == i, "pending order corrupted");
        full.verified(live::Presentation::accepted, false);
        full.submit(static_cast<std::uint32_t>(i + live::pending_limit));
    }
}

void exercise_live_controls() {
    using namespace player;
    WindowState state;
    state.resize(true, true);
    expect(state.minimized && !state.interruption, "live minimize ended session");
    state.resize(false, true);
    expect(state.display_changed && !state.minimized && !state.interruption,
           "restore skipped geometry recheck");
    state.request_toggle();
    state.stop();
    state.resize(false, true);
    expect(state.interruption && !state.toggle, "restore undid stop");
    Overlay overlay;
    const Overlay::Time start{};
    for (auto target : {Button::windowed, Button::diagnostics, Button::sizing, Button::exit}) {
        const auto bounds = button_bounds(target, minimum_width, true);
        expect(hit_test(minimum_width, bounds.left, bounds.top, true) == target,
               "unreachable live control");
        overlay.tab(false, start, true);
        expect(overlay.activate(start) == Button::none, "activated unpainted selection");
        overlay.on_paint(true);
        expect(overlay.activate(start) == target, "lost local keyboard action");
    }
    overlay.tab(true, start, true);
    expect(overlay.focus == Button::sizing, "reverse navigation skipped sizing");
    overlay.tab(true, start, true);
    expect(overlay.focus == Button::diagnostics, "reverse navigation skipped diagnostics");
    overlay.set_focus(Button::none);
    overlay.diagnostics = true;
    expect(!overlay.expire(start + std::chrono::seconds(3)), "active diagnostics expired");
    overlay.diagnostics = false;
    expect(overlay.expire(start + std::chrono::seconds(3)), "idle controls retained");
}

void exercise_live_displays() {
    using namespace player;
    constexpr Bounds left{-2560, -160, 0, 1440};
    constexpr Bounds work{-2560, -160, 0, 1380};
    constexpr Bounds window{-2100, 40, -900, 790};
    constexpr Bounds right{0, 0, 1920, 1080};
    constexpr Bounds smaller{0, 40, 1920, 1080};
    WindowState state;
    state.request_toggle();
    const auto full = state.update(window, left, work, 144, 144);
    const auto fit = fit_picture(full.width(), full.height());
    expect(full.left == -2560 && full.top == -160 && fit.top == 80 && fit.bottom == 1520,
           "16:10 monitor scaled the origin or lost the entire picture");
    // The left monitor disappears while minimized. The restored fullscreen
    // geometry must not replace the original window or its 150% scale.
    state.resize(true, true);
    state.resize(false, true);
    expect(state.update(full, right, smaller, 96, 96).width() == 1920 &&
               state.fullscreen && state.saved_dpi == 144 && state.saved.left == window.left,
           "removal changed the fullscreen restore point");
    state.request_toggle();
    const auto placed = state.update(right, right, smaller, 96, 96);
    expect(!state.fullscreen && placed.left == 0 && placed.top == 40 &&
               placed.width() == 800 && placed.height() == 500,
           "restore lost logical size or crossed the taskbar");
    expect(usable_window(placed, smaller) && !usable_window(right, smaller) &&
               !usable_window({50, 50, 200, 200}, smaller) && !usable_window(window, smaller),
           "accepted unreachable window after system placement");
    for (int repeat = 0; repeat < 20; ++repeat) {
        state.request_toggle();
        state.update(placed, right, smaller, 96, 96);
        state.request_toggle();
        const auto again = state.update(right, right, smaller, 96, 96);
        expect(again.width() == 800 && again.height() == 500 && again.top == 40,
               "repeated fullscreen transitions accumulated drift");
    }
    const auto enlarged = restore(placed, work, 96, 192, 192);
    expect(enlarged.left == -1600 && enlarged.top == 40 && enlarged.right == 0 &&
               enlarged.height() == 1000, "restore failed to upscale or clamp to negative monitor");
    const auto limit = (std::numeric_limits<int>::max)();
    expect(scaled(401, 144) == 602 && scaled(limit, 384) == limit &&
               !scaled(limit, 144, 0), "invalid rounding or overflow in monitor conversion");
    expect(live::control_scale(96, 24, right) == 192 &&
               live::control_scale(192, 24, {0, 0, 600, 360}) == 144,
           "text enlargement or small display ignored");
    for (unsigned dpi : {96u, 120u, 144u, 168u, 192u, 240u, 384u}) {
        for (int width : {scaled(384, dpi), scaled(640, dpi), scaled(1920, dpi)}) {
            int previous = 0;
            for (auto action : buttons) {
                const auto box = button_bounds(action, width, true, dpi);
                expect(box.valid() && box.left > previous && box.right <= width &&
                           box.height() == scaled(36, dpi) &&
                           hit_test(width, box.left, box.top, true, dpi) == action &&
                           hit_test(width, box.right - 1, box.bottom - 1, true, dpi) == action &&
                           hit_test(width, box.right, box.top, true, dpi) == Button::none,
                       "scaled control overlap or stale pointer mapping");
                previous = box.right;
            }
        }
    }
}

void exercise_live_stalls() {
    using namespace std::chrono_literals;
    live::Picture frame;
    const live::Picture::Time start{};
    expect(!frame.visible, "new viewer exposed a previous frame");
    // At 30 updates per second, skips on the 60 Hz source timeline must
    // not cause a blank between current pictures, even with 4 ticks queued.
    for (std::uint32_t tick = 0; tick < 60; tick += 2) {
        const auto now = start + tick * 1000ms / 60;
        expect(!frame.expire(tick + 4, now) && frame.show(tick, now, now) && frame.visible,
               "ordinary skipped ticks cleared a current picture");
    }
    frame = {};
    frame.show(11, start, start);
    expect(!frame.expire(17, start + 499ms) && frame.visible &&
               frame.expire(18, start + 499ms) && !frame.visible,
           "source skipped ahead without clearing the picture");
    frame.show(22, start + 1s, start + 1s);
    expect(!frame.expire(22, start + 1499ms) && frame.expire(22, start + 1500ms) &&
               !frame.visible && !frame.expire(22, start + 2s),
           "silent pipe retained the frame or triggered repeated transitions");
    expect(!frame.show(23, start + 2s, start + 2500ms) && !frame.visible,
           "late output survived a modal resize");
    frame.restore(start + 3s);
    expect(!frame.show(24, start + 2999ms, start + 3s) && !frame.visible,
           "pre-restore picture appeared after minimize");
    expect(frame.show(25, start + 3s, start + 3250ms) && frame.visible &&
               !frame.expire(25, start + 3499ms) && frame.expire(25, start + 3500ms),
           "fresh picture stayed blank or restarted its lifetime after staging");

    live::Stream stream;
    live::Progress progress;
    live::Panel panel;
    const auto has = [&](std::wstring_view part) {
        return std::wstring_view(panel.text).find(part) != std::wstring_view::npos;
    };
    expect(!panel.format(stream, progress, false, true), "invented a preset");
    for (unsigned bitrate : {5'000'000u, 8'000'000u, 12'000'000u}) {
        stream.bitrate = bitrate;
        expect(panel.format(stream, progress, false, true) &&
                   has(live::preset(bitrate)) && has(L"Mbps requested") &&
                   has(L"H.264 Main") && has(L"1920 × 1080") &&
                   has(L"Mute and remote input unavailable") && has(L"leaves the game open"),
               "live bar misrepresented format, bitrate or permissions");
    }
    live::Stream shared(live::Source::display);
    shared.bitrate = 8'000'000;
    expect(panel.format(shared, progress, false, true) && has(L"Shared display") && has(L"View: Fit") &&
               !has(L"synthetic") && has(L"Balanced") &&
               panel.format(shared, progress, true, true) && has(L"Decoded") &&
               !has(L"Verified") && has(L"Display FPS unknown"),
           "shared display diagnostics claimed pattern verification or scanout");
    for (const bool diagnostics : {false, true}) {
        for (const bool picture : {false, true}) {
            expect(panel.format(shared, progress, diagnostics, picture, player::Sizing::one_to_one) &&
                       has(L"View: 1:1") &&
                       panel.format(shared, progress, diagnostics, picture, player::Sizing::fit_down) &&
                       has(L"Fit until there is room for 1:1"),
                   "missing actual or temporary sizing in live controls");
        }
    }
    stream.count = 5;
    stream.payload_bytes = 12 * 1024;
    stream.gaps = 3;
    for (unsigned tick : {0, 1, 2, 6, 7}) {
        progress.submit(tick);
    }
    progress.verified(live::Presentation::accepted, false);
    progress.verified(live::Presentation::hidden, false);
    progress.verified(live::Presentation::superseded, false);
    expect(panel.format(stream, progress, true, true) &&
               has(L"Received 5") && has(L"Verified 3") && has(L"GDI paints 1") &&
               has(L"Hidden 1") && has(L"Superseded 1") && has(L"Source skips 3") &&
               has(L"Pending 2") && has(L"Peak 5") && has(L"12 KiB") && has(L"Display FPS unknown"),
           "diagnostics mixed incompatible observations");
    live::Stream gpu(live::Source::synthetic_d3d11);
    gpu.bitrate = stream.bitrate;
    gpu.count = stream.count;
    progress.verified(live::Presentation::skipped, false);
    expect(panel.format(gpu, progress, true, true) &&
               has(L"Verified 4") && has(L"DXGI accepts 1") && !has(L"GDI") &&
               has(L"Hidden 1") && has(L"Skipped 1") && has(L"Display FPS unknown"),
           "GPU diagnostics mixed distinct submits and skipped pictures");
    for (bool expanded : {false, true}) {
        expect(panel.format(stream, progress, expanded, false) && has(L"Waiting for video") &&
                   !has(L"Verified") && !has(L"GDI") && !has(L"Mbps") && !has(L"FPS"),
               "stalled viewer retained the old health panel");
    }
    player::Overlay overlay;
    overlay.tab(true, start, true);
    overlay.on_paint(true);
    overlay.layout_changed();
    expect(overlay.activate(start) == player::Button::none, "stale keyboard action armed");
    constexpr player::Bounds client{0, 0, 800, 600};
    overlay.on_paint(player::complete_paint(client, client, true));
    expect(overlay.activate(start) == player::Button::exit &&
               !player::complete_blit(client, client, true, 0),
           "blank paint counted as video or blocked local disconnect");
}

void exercise_player_geometry() {
    using namespace player;
    const auto limit = (std::numeric_limits<int>::max)();
    expect(!fit_picture(0, 900).valid() && !fit_picture(200, -1).valid(),
           "invalid player area");
    const auto wide = fit_picture(2560, 1080);
    const auto tall = fit_picture(1920, 1200);
    expect(wide.left == 320 && wide.right == 2240 && wide.height() == 1080 &&
               tall.top == 60 && tall.bottom == 1140 && tall.width() == 1920,
           "wrong centered black borders");
    WindowState state;
    constexpr Bounds monitor{0, 0, 2880, 1800};
    constexpr Bounds window{100, 100, 1540, 1000};
    state.request_toggle();
    const auto full = state.update(window, monitor, monitor, 192, 192);
    const auto fit = state.layout(full.width(), full.height());
    expect(state.fullscreen && fit.sizing == Sizing::fit && fit.picture.left == 0 &&
               fit.picture.top == 90 && fit.picture.width() == 2880 && fit.picture.height() == 1620,
           "wrong default fit at 200% DPI");
    state.one_to_one = true;
    const auto exact = state.layout(full.width(), full.height());
    expect(exact.sizing == Sizing::one_to_one && exact.picture.left == 480 &&
               exact.picture.top == 360 && exact.picture.width() == 1920 && exact.picture.height() == 1080,
           "scaled stream pixels at 200% DPI");
    state.request_toggle();
    const auto restored = state.update(full, monitor, monitor, 192, 192);
    const auto small = state.layout(restored.width(), restored.height());
    expect(small.sizing == Sizing::fit_down && small.picture.width() == 1440 &&
               small.picture.height() == 810 && small.picture.top == 45 && small.picture.left == 0,
           "small restore cropped stream");
    state.resize(true, true);
    state.resize(false, true);
    state.request_toggle();
    const auto next = state.update(restored, monitor, monitor, 96, 96);
    expect(state.layout(next.width(), next.height()).sizing == Sizing::one_to_one,
           "minimize or DPI change forgot 1:1");
    state.one_to_one = false;
    expect(state.layout(next.width(), next.height()).picture.width() == 2880, "could not return to Fit");
    state.one_to_one = true;
    for (int w : {1, 13, 401, 767, 1080, 1366, 1919, 1920, 1921, 2881, 3440, limit}) {
        for (int h : {1, 17, 240, 607, 768, 1079, 1080, 1081, 1801, 1920, 2160, limit}) {
            const auto picture = fit_picture(w, h);
            expect(picture.valid() && picture.left >= 0 && picture.top >= 0 &&
                       picture.right <= w && picture.bottom <= h &&
                       (picture.width() == w || picture.height() == h) &&
                       std::abs(w - picture.right - picture.left) <= 1 &&
                       std::abs(h - picture.bottom - picture.top) <= 1 &&
                       std::abs(9LL * picture.width() - 16LL * picture.height()) <= 8,
                   "player fit cropped, stretched or misplaced frame");
            const auto area = [](Bounds b) { return static_cast<std::int64_t>(b.width()) * b.height(); };
            const auto layout = state.layout(w, h);
            const auto pixel = layout.picture;
            const bool enough = w >= 1920 && h >= 1080;
            expect(layout.sizing == (enough ? Sizing::one_to_one : Sizing::fit_down) &&
                       pixel.width() == (enough ? 1920 : picture.width()) &&
                       pixel.height() == (enough ? 1080 : picture.height()) &&
                       pixel.left == (w - pixel.width()) / 2 && pixel.top == (h - pixel.height()) / 2,
                   "1:1 clipped or misplaced the picture");
            const auto separate = [](Bounds a, Bounds b) {
                return a.right <= b.left || a.left >= b.right || a.bottom <= b.top || a.top >= b.bottom;
            };
            for (const auto video : {picture, pixel}) {
                const auto strips = picture_borders(w, h, video);
                auto remaining = area({0, 0, w, h}) - area(video);
                for (std::size_t i = 0; i < strips.size(); ++i) {
                    const auto strip = strips[i];
                    expect(strip.left >= 0 && strip.top >= 0 && strip.right <= w && strip.bottom <= h &&
                               separate(strip, video), "border clear would overwrite video");
                    for (std::size_t j = 0; j < i; ++j) {
                        expect(separate(strip, strips[j]), "overlapping border clear");
                    }
                    remaining -= area(strip);
                }
                expect(remaining == 0, "missing border clear");
            }
        }
    }
    const Bounds client{0, 0, 800, 600};
    expect(complete_blit(client, client, true, 1080) &&
               !complete_blit(client, client, false, 1080) &&
               !complete_blit(client, {0, 0, 799, 600}, true, 1080) &&
               !complete_blit(client, client, true, 0) &&
               !complete_blit(client, client, true, -1) &&
               !complete_blit({}, {}, true, 1080), "unpainted frame accepted");
}

void exercise_player_controls() {
    using namespace player;
    const Bounds monitor{-1920, 0, 0, 1080};
    const Bounds work{-1920, 40, 0, 1080};
    const Bounds start{-1600, 150, -500, 900};
    const Bounds smaller{0, 0, 1000, 700};
    const Bounds available{0, 0, 1000, 660};
    const auto same = [](Bounds a, Bounds b) {
        return a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom;
    };
    WindowState state;
    state.request_toggle(true);
    expect(!state.toggle && !state.fullscreen, "key repeat triggered fullscreen");
    state.request_toggle();
    expect(same(state.update(start, monitor, work), monitor) && state.fullscreen &&
               !state.toggle, "fullscreen lost monitor origin");
    state.request_toggle();
    expect(same(state.update(monitor, monitor, work), start) && !state.fullscreen,
           "lost windowed bounds");
    state.request_toggle();
    state.update(start, monitor, work);
    state.display_changed = true;
    expect(same(state.update(monitor, smaller, available), smaller) &&
               same(state.saved, start) && !state.display_changed, "lost fullscreen restore point");
    state.request_toggle();
    expect(same(state.update(smaller, smaller, available), available),
           "removed display left an unreachable window");
    state.display_changed = true;
    expect(same(state.update({900, 600, 1500, 900}, smaller, available),
                {400, 360, 1000, 660}), "windowed bounds outside work area");
    expect(!restore(start, {0, 0, minimum_width - 1, 700}).valid(), "work area too small");
    state.stop(true);
    state.stop();
    state.request_toggle();
    expect(!state.toggle && std::string_view(state.interruption) == "player-minimized",
           "minimization was silently reversed");
    WindowState restart;
    expect(!restart.interruption && !restart.fullscreen, "stale player state");
    restart.stop();
    expect(std::string_view(restart.interruption) == "player-cancelled", "lost local exit");
}

void exercise_fullscreen_overlay() {
    using namespace player;
    using namespace std::chrono_literals;
    const Overlay::Time start{};
    const auto none = Button::none;
    for (int width : {minimum_width, 1365, 1920, 3440}) {
        const auto first = button_bounds(Button::windowed, width);
        const auto last = button_bounds(Button::exit, width);
        expect(first.valid() && last.valid() && first.left >= 0 && first.right < last.left &&
                   last.right <= width && first.top > 0 && last.bottom <= minimum_height &&
                   hit_test(width, first.left, first.top) == Button::windowed &&
                   hit_test(width, first.right, first.top) == none &&
                   hit_test(width, last.right - 1, last.bottom - 1) == Button::exit &&
                   hit_test(width, last.left, last.bottom) == none &&
                   hit_test(width, -1, 16) == none, "overlay placement or edge hit");
    }

    const Bounds client{0, 0, 1920, 1080};
    const auto full = complete_blit(client, client, true, 1080);
    const auto partial = complete_blit(client, {0, 0, 1920, 56}, true, 56);
    Overlay controls;
    controls.reveal(start);
    controls.on_paint(full);
    expect(controls.painted && !controls.expire(start + 1999ms) &&
               controls.expire(start + 2s) && !controls.visible && !controls.painted,
           "wrong initial hide deadline");
    controls.on_paint(full);
    expect(!controls.painted && controls.move(none, start + 3s) &&
               !controls.move(none, start + 4s) && !controls.expire(start + 5s) &&
               controls.expire(start + 6s), "hidden paint or movement deadline");

    for (auto target : {Button::windowed, Button::sizing, Button::exit}) {
        Overlay pointer;
        pointer.down(target, start);
        pointer.on_paint(full); // reveal between press and release
        expect(pointer.up(target, start) == none && !pointer.expire(start + 3s),
               "hidden click activated or hover expired");
        pointer.down(target, start + 3s);
        pointer.move(none, start + 4s);
        expect(!pointer.expire(start + 7s) && pointer.up(none, start + 7s) == none,
               "press expired or released outside");
        pointer.down(target, start + 7s);
        pointer.leave();
        expect(pointer.up(target, start + 7s) == none, "stale press after leaving window");
        pointer.down(target, start + 7s);
        expect(pointer.up(target, start + 7s) == target, "deliberate click lost");
        pointer.down(target, start + 7s);
        pointer.layout_changed();
        pointer.on_paint(full);
        expect(pointer.up(target, start + 7s) == none, "press survived layout change");
        pointer.leave();
        expect(pointer.expire(start + 9s), "stuck hover");
        pointer.move(target, start + 10s);
        pointer.on_paint(partial);
        pointer.down(target, start + 10s);
        expect(pointer.up(target, start + 10s) == none, "partial reveal activated");
    }

    Overlay keyboard;
    expect(keyboard.activate(start) == none && keyboard.visible &&
               keyboard.focus == Button::windowed && keyboard.activate(start) == none,
           "unseen keyboard activation");
    keyboard.on_paint(full);
    expect(!keyboard.expire(start + 3s) && keyboard.activate(start + 3s) == Button::windowed,
           "focused windowed action expired");
    keyboard.tab(false, start + 4s);
    expect(keyboard.activate(start + 4s) == none, "new selection activated before paint");
    keyboard.on_paint(full);
    expect(keyboard.activate(start + 4s) == Button::exit, "keyboard exit inaccessible");
    keyboard.layout_changed();
    expect(keyboard.activate(start + 4s) == none, "unpainted selection after layout change");
    keyboard.on_paint(full);
    expect(keyboard.activate(start + 4s) == Button::exit, "display change lost focus");
    keyboard.tab(false, start + 5s);
    expect(keyboard.focus == none && keyboard.expire(start + 7s), "tab trapped focus");
    keyboard.tab(true, start + 8s);
    expect(keyboard.visible && keyboard.focus == Button::exit, "reverse tab lost exit");
    keyboard.tab(true, start + 8s);
    expect(keyboard.focus == Button::windowed, "reverse tab lost windowed action");
    keyboard.down(none, start + 8s);
    expect(keyboard.focus == none, "clicking picture kept stale keyboard focus");

    // A clipped exposure can redraw both buttons without a full-client paint.
    // Returning to the previous selection must not reuse its old focus border.
    for (bool reverse : {true, false}) {
        Overlay cycle;
        const auto first = reverse ? Button::exit : Button::windowed;
        cycle.tab(reverse, start);
        cycle.on_paint(full);
        cycle.tab(reverse, start);
        cycle.on_paint(partial);
        expect(cycle.activate(start) == none, "partial repaint armed a new selection");
        cycle.tab(!reverse, start);
        expect(cycle.focus == first && cycle.activate(start) == none,
               "partial repaint allowed stale keyboard activation");
        cycle.on_paint(full);
        expect(cycle.activate(start) == first, "full repaint failed to restore keyboard access");

        cycle.down(none, start);
        expect(cycle.focus == none && cycle.painted_focus == none,
               "picture click retained painted selection");
        cycle.up(none, start);
        cycle.on_paint(partial);
        cycle.tab(reverse, start);
        expect(cycle.activate(start) == none, "picture click reused stale focus");
        cycle.on_paint(full);
        expect(cycle.activate(start) == first, "lost keyboard access after picture click");
    }
}

void exercise_interruptions() {
    // Fresh instances model independent starts after stopping with pending work.
    for (int attempt = 0; attempt < 2; ++attempt) {
        ReplayProgress progress(continuous_frames, true);
        ContinuousStats stats;
        expect(!stats.blits && !stats.peak_pending, "stale counters after restart");
        while (ContinuousStats::can_submit(progress)) {
            progress.submitted_one();
            stats.submitted(progress, synthetic_pts(progress.submitted()));
        }
        expect(progress.submitted() == 60 && stats.late_inputs == 60 &&
                   stats.peak_pending == 60 && !stats.within_limits(), "queue cap or input deadline");
        rejects<std::logic_error>([&] { stats.presented(progress, 1); });
        progress.verified_one(0);
        stats.presented(progress, 1'000'000);
        expect(!stats.stalls && !stats.missed_deadlines && ContinuousStats::can_submit(progress),
               "exact deadline should count");
        progress.verified_one(1);
        rejects<std::logic_error>([&] { stats.presented(progress, 0); });
        stats.presented(progress, 2'000'001);
        expect(stats.blits == 2 && stats.stalls == 1 && stats.cadence_outliers == 1 &&
                   stats.missed_deadlines == 1 && stats.max_gap == 1'000'001,
               "missed late presentation");
        progress.verified_one(2); // stop between conversion and paint
        expect(progress.submitted() - stats.blits == 58 && progress.verified() == 3 &&
                   stats.unfinished_gap(4'000'001) == 2'000'000 &&
                   progress.result() == ReplayResult::incomplete && !stats.within_limits(),
               "missing paint counted as a presented frame");
    }
}

} // namespace

int main() {
    try {
        exercise_memory_validator();
        exercise_received();
        exercise_early_output();
        exercise_drain_only(60);
        exercise_drain_only(6);
        exercise_continuous();
        exercise_interruptions();
        exercise_live_stream();
        exercise_live_controls();
        exercise_live_displays();
        exercise_live_stalls();
        exercise_player_geometry();
        exercise_player_controls();
        exercise_fullscreen_overlay();
        std::cout << "pre-EOS, received, live stream, 234000-tick display, phase and player checks passed\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "pre-EOS test failed: " << error.what() << '\n';
        return 1;
    }
}
