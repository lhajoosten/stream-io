#include "pre_eos_contract.hpp"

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

} // namespace

int main() {
    try {
        exercise_memory_validator();
        exercise_early_output();
        exercise_drain_only(60);
        exercise_drain_only(6);
        std::cout << "pre-EOS fixture and phase checks passed\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "pre-EOS test failed: " << error.what() << '\n';
        return 1;
    }
}
