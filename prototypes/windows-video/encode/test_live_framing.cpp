#include "live_stream.hpp"
#include "../decode/live_contract.hpp"

#include <algorithm>
#include <cassert>
#include <fstream>
#include <string>

using namespace windows_video;
namespace reader = windows_video::decode_fixture;

std::string fixture() {
    std::ifstream input(LIVE_FRAMING_FIXTURE);
    assert(input);
    std::string line;
    std::getline(input, line); // Description, followed by 60 and 120 fps examples.
    std::getline(input, line);
    if (pattern_rate == 120) std::getline(input, line);
    assert(!line.empty() && line.size() % 2 == 0);
    std::string bytes;
    for (std::size_t i = 0; i < line.size(); i += 2) {
        bytes.push_back(static_cast<char>(std::stoul(line.substr(i, 2), nullptr, 16)));
    }
    return bytes;
}

void put32(std::string& bytes, std::size_t offset, std::uint32_t value) {
    for (int i = 3; i >= 0; --i) {
        bytes[offset + i] = static_cast<char>(value & 255);
        value >>= 8;
    }
}

void expect_reader(std::string_view input, std::string_view error = {}) {
    reader::live::Stream stream(reader::live::Source::display);
    auto read = [&](std::uint8_t* output, std::size_t size) {
        const auto count = std::min({input.size(), size, std::size_t{3}});
        std::memcpy(output, input.data(), count);
        input.remove_prefix(count);
        return count;
    };
    try {
        while (stream.next(read)) {}
        assert(error.empty() && stream.ended && stream.count == 2 && stream.tick == 7);
    } catch (const reader::ReceivedMismatch& failure) {
        assert(!error.empty() && failure.stage == error);
        return;
    }
    assert(error.empty());
}

template<class F> void rejects(F action) {
    try { action(); } catch (const std::invalid_argument&) { return; }
    assert(false);
}

int main() {
    const auto golden = fixture();
    const auto first_size = static_cast<std::size_t>(static_cast<unsigned char>(golden[31]));
    const auto second = 32 + first_size;
    const auto end = second + 32 + 5;
    assert(golden.size() == end + 8);
    const auto first_body = std::string_view(golden).substr(32, first_size);
    const auto second_body = std::string_view(golden).substr(second + 32, 5);
    std::string written;
    auto write = [&](std::string_view bytes) { written.append(bytes); };
    live::Stream writer(share_preset);
    rejects([&] { writer.finish(write); });
    rejects([&] { writer.frame(1, 100, 101, first_body, write); });
    writer.frame(0, 100, 101, first_body, write);
    rejects([&] { writer.frame(0, 200, 201, second_body, write); });
    rejects([&] { writer.frame(live::tick_limit, 200, 201, second_body, write); });
    rejects([&] { writer.frame(7, 200, 199, second_body, write); });
    rejects([&] { writer.frame(7, 200, 201, {}, write); });
    rejects([&] { writer.frame(7, 200, 201, std::string(live::max_payload + 1, 'x'), write); });
    writer.frame(7, 200, 201, second_body, write);
    writer.finish(write);
    assert(written == golden);
    expect_reader(golden);

    auto bad = golden;
    put32(bad, second + 4, 0);
    expect_reader(bad, "live-sequence");
    bad = golden;
    put32(bad, second + 4, live::tick_limit);
    expect_reader(bad, "live-sequence");
    bad = golden;
    put32(bad, second + 8, pattern_rate == 120 ? 8'000'000 : 60'000'000);
    expect_reader(bad, "live-header");
    bad = golden;
    bad[second + 27] = 99; // encoded before source
    expect_reader(bad, "live-header");
    for (auto size : {0u, (1u << 20) + 1}) {
        bad = golden;
        put32(bad, second + 28, size);
        expect_reader(bad, "live-header");
    }
    bad = golden;
    put32(bad, end + 4, 7); // END counts records, not the last tick.
    expect_reader(bad, "live-end");
    bad = golden;
    bad[37] = 100; // H.264 High profile is not the selected Main profile.
    expect_reader(bad, "live-h264");

    // Both endpoints permit the maximum size. Padding follows the P-slice prefix.
    std::string max_body(second_body);
    max_body.resize(live::max_payload, static_cast<char>(0xff));
    std::string max_wire;
    live::Stream max_writer(share_preset);
    auto collect = [&](std::string_view bytes) { max_wire.append(bytes); };
    max_writer.frame(0, 100, 101, first_body, collect);
    max_writer.frame(7, 200, 201, max_body, collect);
    max_writer.finish(collect);
    expect_reader(max_wire);
}
