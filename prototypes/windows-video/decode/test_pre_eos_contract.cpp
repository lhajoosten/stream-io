#include "continuous_contract.hpp"
#include "player_contract.hpp"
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
    for (int w : {1, 13, 401, 767, 1080, 1366, 1920, 3440, limit}) {
        for (int h : {1, 17, 240, 607, 768, 1080, 1920, 2160, limit}) {
            const auto picture = fit_picture(w, h);
            expect(picture.valid() && picture.left >= 0 && picture.top >= 0 &&
                       picture.right <= w && picture.bottom <= h &&
                       (picture.width() == w || picture.height() == h) &&
                       std::abs(w - picture.right - picture.left) <= 1 &&
                       std::abs(h - picture.bottom - picture.top) <= 1 &&
                       std::abs(9LL * picture.width() - 16LL * picture.height()) <= 8,
                   "player fit cropped, stretched or misplaced frame");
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

    for (auto target : {Button::windowed, Button::exit}) {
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
        exercise_player_geometry();
        exercise_player_controls();
        exercise_fullscreen_overlay();
        std::cout << "pre-EOS fixture, received unit, phase and player checks passed\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "pre-EOS test failed: " << error.what() << '\n';
        return 1;
    }
}
