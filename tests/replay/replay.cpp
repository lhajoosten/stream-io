// Feed observed input ticks into the shipping schedule and bitstream guards.
// These are parser prefixes, not decodable pictures or an emulation of NVENC.
#include "encode/live_stream.hpp"
#include "scene.hpp"
#include "decode/live_h264.hpp"

#include <charconv>
#include <iostream>
#include <string>

namespace {
using namespace windows_video;
using namespace std::string_literals;
static_assert(pattern_width == 2560 && pattern_height == 1440 && pattern_rate == 120);

// Same Main-profile level 5.2 fixture as decode/test_desktop_profile.cpp.
const auto qhd120 = "\0\0\0\1\x67\x4d\x40\x34\xd9\0\x28\0\xb5\xb0\x11"
                    "\0\0\3\0\1\0\0\3\0\xf0\x0f\x18\x32\x48"
                    "\0\0\0\1\x68\xeb\xc3\xcb\x20\0\0\1\x65\xb8"s;
const auto predicted = "\0\0\1\x41\xe0"s;
const auto bare_idr = "\0\0\1\x65\xb8"s;

void require(bool ok, const char* message) {
    if (!ok) throw std::runtime_error(message);
}

unsigned number(std::string_view text) {
    unsigned value = 0;
    const auto end = text.data() + text.size();
    const auto result = std::from_chars(text.data(), end, value);
    require(result.ec == std::errc{} && result.ptr == end, "invalid count");
    return value;
}

enum class Fault { none, missing_headers, wrong_pts, oversized };

void run(unsigned rate, std::string_view ticks, unsigned inputs, Fault fault) {
    sustained::Progress schedule(120'000); // exactly 1,000 clock units per tick
    live::Stream wire({"replay", rate * 1'000'000});
    auto sink = [](std::string_view) {};
    bool repeated = false;
    std::uint64_t source = 0;
    for (unsigned tick = 0; tick < ticks.size(); ++tick) {
        const auto mark = ticks[tick];
        if (mark == '.') continue;
        require(mark == 'N' || (mark == 'R' && schedule.submitted()), "invalid acquisition");
        const auto now = tick * 1000ULL;
        if (mark == 'N') source = now;
        require(schedule.request(), "input credit overflow");
        require(!schedule.advance(now, [&](unsigned actual, unsigned) {
            require(actual == tick, "scheduler diverged");
            return now;
        }), "early end");
        const bool first = !schedule.received();
        const bool key = first || (repeated && mark == 'N') || schedule.received() % 60 == 0;
        repeated = mark == 'R';
        const auto& sample = key ? qhd120 : predicted;
        AnnexBMarkers markers;
        const auto valid = [&](std::string_view bytes) {
            return decode_fixture::live::check_picture(bytes, first, markers, rate != 60);
        };
        if (fault != Fault::none && schedule.submitted() == inputs) {
            // Different violations can all leave one accepted input without output.
            if (fault == Fault::missing_headers) {
                require(valid(qhd120) && !valid(bare_idr), "IDR header guard");
            } else if (fault == Fault::wrong_pts) {
                require(!schedule.output(pts(tick) + 1, key, now, 1), "accepted wrong PTS");
            } else {
                const auto accepts = [&](std::size_t size) {
                    return live::Frame{tick, source, now, size}.valid_after(live::Frame{0,0,0,1});
                };
                require(accepts(live::max_payload) && !accepts(live::max_payload + 1), "payload limit");
            }
            require(schedule.pending() == 1 && schedule.received() == inputs - 1 &&
                    !live::drained(schedule), "mismatch incorrectly completed");
            return;
        }
        require(valid(sample), "valid H.264 prefix rejected");
        require(schedule.output(pts(tick), key, now, static_cast<unsigned>(sample.size())),
                "encoder output order");
        wire.frame(tick, source, now, sample, sink);
    }
    require(fault == Fault::none && schedule.received() == inputs, "wrong submitted count");
    require(schedule.advance(schedule.duration(), [](unsigned, unsigned) {return 0ULL;}) &&
            live::drained(schedule), "incomplete drain");
    wire.finish(sink);
}
void scene_checks(unsigned rate) {
    std::string ticks;
    unsigned previous = 8;
    for (unsigned tick = 0; tick < live::tick_limit; ++tick) {
        const auto image = replay::scene(tick);
        require(image < 8, "scene out of bounds");
        ticks += image == previous ? 'R' : 'N';
        previous = image;
    }
    require(ticks[346] == 'R' && ticks[347] == 'N' && ticks[361] == 'N' &&
            replay::luma(0, 0, 0) != replay::luma(5, 0, 0), "missing scene cut");
    run(rate, ticks, live::tick_limit, Fault::none);
}
} // namespace

int main(int argc, char** argv) try {
    require(argc == 5, "expected Mbps, ticks, inputs and outputs");
    const auto rate = number(argv[1]);
    const std::string_view ticks(argv[2]);
    const auto inputs = number(argv[3]);
    const auto encoded = number(argv[4]);
    require((rate == 60 || rate == 120) && ticks.size() == live::tick_limit &&
            inputs && inputs <= ticks.size() && encoded <= inputs, "invalid trial");
    scene_checks(rate);
    run(rate, ticks, inputs, Fault::none);
    if (inputs == encoded + 1) {
        for (auto fault : {Fault::missing_headers, Fault::wrong_pts, Fault::oversized}) {
            run(rate, ticks, inputs, fault);
        }
        std::cout << "  simulated " << rate << " Mbps, rejected at tick "
                  << ticks.find_last_not_of('.') << " (headers, timestamp, size tested separately)\n";
    }
    return 0;
} catch (const std::exception& e) {
    std::cerr << e.what() << '\n';
    return 1;
}
