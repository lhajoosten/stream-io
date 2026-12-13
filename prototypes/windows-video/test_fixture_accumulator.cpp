#include "fixture_accumulator.hpp"

#include <filesystem>
#include <fstream>
#include <iostream>
#include <limits>
#include <random>
#include <stdexcept>
#include <string>
#include <string_view>
#include <system_error>
#include <utility>

namespace {

using windows_video::CaptureDisposition;
using windows_video::CaptureKind;
using windows_video::FixtureAccumulator;

constexpr std::string_view init("\0\0\1\x67\x80\0\0\1\x68\x80\0\0\1\x65\x80", 15);
constexpr std::string_view slice("\0\0\1\x41\x80", 5);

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

std::uint64_t enqueue(FixtureAccumulator& state, std::uint64_t timestamp) {
    const auto receipt = state.observe(CaptureKind::desktop_image, timestamp, timestamp, timestamp);
    expect(receipt.disposition == CaptureDisposition::queued, "expected queued image");
    return receipt.frame.value().id;
}

void write(const std::filesystem::path& path, std::string_view bytes) {
    if (std::filesystem::exists(path)) {
        throw std::runtime_error("test paths must be fresh");
    }
    std::ofstream output(path, std::ios::binary);
    output.exceptions(std::ios::badbit | std::ios::failbit);
    output.write(bytes.data(), static_cast<std::streamsize>(bytes.size()));
    output.close();
}

void exercise_handoff(const std::filesystem::path& scratch) {
    FixtureAccumulator state("capture", 2, 3, 10);
    const auto timeout = state.observe(CaptureKind::timeout, 8, 9, 0);
    const auto pointer = state.observe(CaptureKind::pointer_only, 9, 10, 0);
    expect(timeout.disposition == CaptureDisposition::no_image && !timeout.frame &&
               pointer.disposition == CaptureDisposition::no_image && !pointer.frame,
           "non-image acquisition consumed an ID");
    for (std::uint64_t tick = 10; tick != 14; ++tick) {
        const auto result = state.observe(CaptureKind::desktop_image, tick, tick, tick);
        const auto stamp = result.frame.value();
        expect(result.disposition == CaptureDisposition::queued && stamp.id == tick - 9 &&
                   stamp.pts_100ns == (tick - 10) * 10'000'000 / 3,
               "wrong capture ID or encoder-input PTS");
    }
    const auto full = state.observe(CaptureKind::desktop_image, 14, 14, 14);
    expect(full.disposition == CaptureDisposition::dropped_capacity && full.frame &&
               full.frame->id == 5 && full.frame->pts_100ns == 13'333'333,
           "saturation did not record the dropped ID");
    rejects<std::invalid_argument>([&] { state.append_annex_b(2, slice); });
    rejects<std::invalid_argument>([&] { state.drop(5); });
    rejects<std::logic_error>([&] { (void)std::move(state).finish(); });
    state.append_annex_b(1, init);
    state.drop(2);
    rejects<std::invalid_argument>([&] { state.drop(2); });
    state.append_annex_b(3, slice);
    state.drop(4);
    expect(enqueue(state, 15) == 6, "dropped IDs were renumbered");
    state.append_annex_b(6, slice);

    auto pair = std::move(state).finish();
    const auto index = scratch / "accumulator-index-test.csv";
    const auto media = scratch / "accumulator-data-test.h264";
    write(index, pair.index);
    write(media, {pair.fixture.annex_b.data(), pair.fixture.annex_b.size()});
    const auto read = windows_video::load_fixture(index, media);
    expect(windows_video::format_fixture_index(read) == pair.index &&
               read.annex_b == pair.fixture.annex_b, "fixture did not round-trip");
    expect(read.run_id == "capture" && read.stream_epoch == 2 && read.frames.size() == 3 &&
               read.frames[0].id == 1 && read.frames[1].id == 3 && read.frames[2].id == 6 &&
               read.frames[1].offset == 15 && read.frames[2].offset == 20 &&
               read.frames[1].pts_100ns == 6'666'666 && read.frames[2].pts_100ns == 16'666'666,
           "frame identity, offsets, or floor PTS did not survive replay");
}

void exercise_failures() {
    FixtureAccumulator state("validated", 0, 10'000'000, 1000);
    rejects<std::invalid_argument>([&] { state.observe(CaptureKind::timeout, 99, 100, 90); });
    rejects<std::invalid_argument>([&] { state.observe(CaptureKind::desktop_image, 1001, 1000, 1000); });
    rejects<std::invalid_argument>([&] { state.observe(CaptureKind::desktop_image, 998, 999, 999); });
    rejects<std::invalid_argument>([&] { state.observe(CaptureKind::desktop_image, 998, 999, 1000); });
    rejects<std::invalid_argument>([&] { enqueue(state, 200'001'001); });
    expect(state.observe(CaptureKind::desktop_image, 1001, 1002, 1000).frame.value().id == 1,
           "invalid timing advanced state or buffered updates were rejected");
    rejects<std::invalid_argument>([&] { state.observe(CaptureKind::desktop_image, 1002, 1003, 1000); });
    rejects<std::invalid_argument>([&] { enqueue(state, 1001); });
    rejects<std::invalid_argument>([&] { state.append_annex_b(1, {}); });
    const auto too_big = std::string(32 * 1024 * 1024 + 1, 'x');
    rejects<std::overflow_error>([&] { state.append_annex_b(1, too_big); });
    state.append_annex_b(1, init);
    expect(enqueue(state, 1002) == 2, "rejected event consumed an ID");
    state.append_annex_b(2, slice);
    const auto pair = std::move(state).finish();
    expect(pair.fixture.frames.size() == 2 && pair.fixture.frames[1].offset == init.size() &&
               pair.fixture.annex_b.size() == (init.size() + slice.size()), "overflow mutated fixture");

    FixtureAccumulator quantized("quantized", 0, 1'000'000'000'000, 1);
    expect(enqueue(quantized, 1) == 1, "wrong initial quantization ID");
    rejects<std::invalid_argument>([&] { enqueue(quantized, 2); });
    expect(enqueue(quantized, 100'001) == 2, "rejected PTS advanced state");
    FixtureAccumulator bad_nal("bad_nal", 0, 1, 1);
    bad_nal.append_annex_b(enqueue(bad_nal, 1), slice);
    rejects<std::runtime_error>([&] { (void)std::move(bad_nal).finish(); });
}

void exercise_frame_limit() {
    FixtureAccumulator state("bounded", 0, 100, 1);
    for (std::uint64_t id = 1; id <= 1200; ++id) {
        state.append_annex_b(enqueue(state, id), id == 1 ? init : slice);
    }
    const auto pending = enqueue(state, 1201);
    rejects<std::overflow_error>([&] { state.append_annex_b(pending, slice); });
    state.drop(pending);
    auto pair = std::move(state).finish();
    expect(pair.fixture.frames.size() == 1200 && pair.fixture.frames.back().id == 1200 &&
               pair.fixture.annex_b.size() == init.size() + 1199 * slice.size(),
           "frame overflow mutated the fixture");
}

std::filesystem::path create_scratch_directory() {
    const auto parent = std::filesystem::current_path();
    std::random_device random;
    for (unsigned attempt = 0; attempt < 32; ++attempt) {
        const auto candidate = parent / ("fixture-accumulator-" + std::to_string(random()) +
                                         "-" + std::to_string(random()));
        std::error_code error;
        if (std::filesystem::create_directory(candidate, error)) {
            return candidate;
        }
        if (error && error != std::errc::file_exists) {
            throw std::filesystem::filesystem_error("create test directory", candidate, error);
        }
    }
    throw std::runtime_error("could not reserve a fresh test directory");
}

class ScratchDirectory {
public:
    ScratchDirectory() : path(create_scratch_directory()) {}
    ScratchDirectory(const ScratchDirectory&) = delete;
    ScratchDirectory& operator=(const ScratchDirectory&) = delete;

    ~ScratchDirectory() {
        std::error_code error;
        std::filesystem::remove_all(path, error);
        if (error) {
            std::cerr << "could not remove test directory: " << error.message() << '\n';
        }
    }

    const std::filesystem::path path;
};

void exercise(const std::filesystem::path& directory) {
    exercise_handoff(directory);
    exercise_failures();
    exercise_frame_limit();
}

}  // namespace

int main(int argc, char** argv) {
    try {
        if (argc == 1) {
            const ScratchDirectory scratch;
            exercise(scratch.path);
        } else if (argc == 2) {
            exercise(argv[1]);
        } else {
            throw std::invalid_argument("provide at most one fresh test directory");
        }
        std::cout << "fixture accumulator checks passed\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "fixture accumulator test failed: " << error.what() << '\n';
        return 1;
    }
}
