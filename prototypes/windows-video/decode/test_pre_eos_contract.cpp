#include "continuous_contract.hpp"
#include "received_contract.hpp"

#include <iostream>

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
        std::cout << "pre-EOS fixture, received unit and phase checks passed\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "pre-EOS test failed: " << error.what() << '\n';
        return 1;
    }
}
