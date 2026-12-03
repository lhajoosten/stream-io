#include "fixture_index.hpp"

#include <iostream>
#include <limits>
#include <stdexcept>
#include <string_view>

namespace {

using windows_video::Fixture;
using windows_video::format_fixture_index;

Fixture two_pictures() {
    return {"build_1", 3, 10'000'000, 1000,
            {{1, 0, 15, 998, 1003, 1000, 0}, {3, 15, 5, 167669, 167670, 167667, 166667}},
            {0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 1,
             0, 0, 1, 0x41, 1}};
}

void expect(bool condition, const char* message) {
    if (!condition) {
        throw std::logic_error(message);
    }
}

template <typename Change>
void rejects(Change change, std::string_view reason) {
    auto fixture = two_pictures();
    change(fixture);
    try {
        (void)format_fixture_index(fixture);
    } catch (const std::runtime_error& error) {
        expect(std::string_view(error.what()).find(reason) != std::string_view::npos,
               error.what());
        return;
    }
    throw std::logic_error("accepted invalid fixture");
}

}  // namespace

int main() {
    try {
        auto fixture = two_pictures();
        const auto csv = format_fixture_index(fixture);
        expect(csv ==
                   "stream-io-fixture-index,1\n"
                   "run_id,stream_epoch,qpc_frequency,pattern_start_qpc\n"
                   "build_1,3,10000000,1000\n"
                   "frame_id,byte_offset,byte_length,acquire_start_qpc,acquire_return_qpc,"
                   "source_update_qpc,pts_100ns\n"
                   "1,0,15,998,1003,1000,0\n"
                   "3,15,5,167669,167670,167667,166667\n",
               "unexpected canonical CSV");
        fixture.frames.back().id = std::numeric_limits<std::uint64_t>::max();
        expect(format_fixture_index(fixture).find("\n18446744073709551615,15,5,") !=
                   std::string_view::npos,
               "uint64 frame ID was not preserved");

        rejects([](auto& data) { data.run_id = "bad,header"; }, "run_id");
        rejects([](auto& data) { data.frames.clear(); }, "access units");
        rejects([](auto& data) { data.frames.resize(1201); }, "access units");
        rejects([](auto& data) { data.annex_b.clear(); }, "fixture size");
        rejects([](auto& data) { data.qpc_frequency = 0; }, "frequency");
        rejects([](auto& data) { data.frames.back().offset++; }, "byte_offset");
        rejects([](auto& data) { data.frames.back().pts_100ns++; }, "QPC-derived PTS");
        rejects([](auto& data) { data.frames.back().id = 1; }, "strictly increase");
        rejects([](auto& data) { data.frames.back().acquire_start_qpc = 1002; }, "overlap");
        rejects([](auto& data) { data.annex_b.back() = 0; }, "no payload");
        rejects([](auto& data) { data.annex_b.push_back(1); data.frames.pop_back(); },
                "cover the entire fixture");
        std::cout << "fixture writer checks passed\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "fixture writer test failed: " << error.what() << '\n';
        return 1;
    }
}
