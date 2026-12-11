#include "presentation_bridge.hpp"
#include "../present/preview_policy.hpp"

#include <algorithm>
#include <cstdlib>
#include <iostream>
#include <limits>

using windows_video::decode_fixture::PresentationBridge;
using namespace present_reference;

void require_at(bool condition, int line) {
    if (!condition) {
        std::cerr << "presentation bridge assertion failed at line " << line << '\n';
        std::exit(1);
    }
}

#define require(condition) require_at((condition), __LINE__)

int main() {
    std::uint32_t duration = 0;
    require(parse_duration(std::string_view{"100"}, duration) && duration == 100);
    require(parse_duration(std::wstring_view{L"5000"}, duration) && duration == 5000);
    require(!parse_duration(std::string_view{"99"}, duration));
    require(!parse_duration(std::string_view{"0500"}, duration));
    require(!parse_duration(std::string_view{"5001"}, duration));
    require(!parse_duration(std::string_view{"+500"}, duration));
    const PreviewClock::time_point start{};
    const auto deadline = start + preview_preparation_budget;
    require(preparation_open(start, deadline));
    require(!preparation_open(deadline, deadline));
    PresentationBridge bridge;
    constexpr auto pitch = frame_width + 32;
    std::vector<std::uint8_t> nv12(nv12_span(pitch, coded_rows), 77);
    for (std::size_t row = 0; row < coded_rows; ++row) {
        std::fill_n(nv12.data() + row * pitch, frame_width,
                    static_cast<std::uint8_t>(row < visible_rows ? 16 : 235));
    }
    for (std::size_t row = 0; row < coded_rows / 2; ++row) {
        std::fill_n(nv12.data() + (coded_rows + row) * pitch, frame_width, std::uint8_t{128});
    }
    nv12[0] = 63;
    nv12[pitch + frame_width - 1] = 235;
    nv12[coded_rows * pitch] = 102;
    nv12[coded_rows * pitch + 1] = 240;

    const auto test = [&](std::size_t id, std::uint64_t pts, std::size_t size,
                          std::size_t stride, std::size_t rows) {
        return bridge.accept(id, pts, nv12.data(), size, stride, rows);
    };
    require(!test(2, 0, nv12.size(), pitch, coded_rows));
    require(!test(1, 1, nv12.size(), pitch, coded_rows));
    require(!test(1, 0, nv12.size() - 1, pitch, coded_rows));
    require(!test(1, 0, nv12.size(), frame_width - 1, coded_rows));
    require(!test(1, 0, nv12.size(), pitch, coded_rows - 1));
    require(!test(1, 0, nv12.size(), (std::numeric_limits<std::size_t>::max)(), coded_rows));
    require(!bridge.accept(1, 0, nullptr, nv12.size(), pitch, coded_rows));
    require(bridge.count() == 0 && bridge.frame().empty());
    require(test(1, 0, nv12.size(), pitch, coded_rows));
    const auto red = bgra({63, 102, 240});
    require(bridge.frame().size() == bgra_size &&
            std::equal(red.begin(), red.end(), bridge.frame().begin()));
    require(bridge.frame()[(frame_width * 2 - 1) * 4] == 255);
    require(bridge.frame()[bgra_size - 4] == 0 && bridge.frame()[bgra_size - 1] == 255);
    require(!test(1, 0, nv12.size(), pitch, coded_rows));
    nv12[0] = 235;
    require(bridge.count() == 1 && std::equal(red.begin(), red.end(), bridge.frame().begin()));

    // A native 1080-row resource must begin its UV plane at row 1080, not 1088.
    std::vector<std::uint8_t> visible(nv12_span(frame_width, visible_rows), 128);
    std::fill_n(visible.data(), frame_width * visible_rows, std::uint8_t{235});
    for (std::size_t id = 2; id <= 60; ++id) {
        const auto pts = (id - 1) * 10'000'000ull / 60;
        require(bridge.accept(id, pts, visible.data(), visible.size(), frame_width, visible_rows));
    }
    require(!bridge.accept(61, 10'000'000, visible.data(), visible.size(), frame_width, visible_rows));
    require(bridge.count() == 60 && bridge.frame()[0] == 255 && bridge.frame()[bgra_size - 1] == 255);
    const auto frame = std::move(bridge).take_frame();
    require(frame.size() == bgra_size && frame[0] == 255);
    PresentationBridge continuous(true);
    for (std::size_t id = 1; id <= 61; ++id) {
        if (id == 61) {
            require(!continuous.accept(1, 0, visible.data(), visible.size(), frame_width, visible_rows));
            require(!continuous.accept(id, 0, visible.data(), visible.size(), frame_width, visible_rows));
        }
        require(continuous.accept(id, (id - 1) * 10'000'000ull / 60,
                                  visible.data(), visible.size(), frame_width, visible_rows));
    }
    require(continuous.count() == 61 && continuous.frame().size() == bgra_size);
    std::cout << "reference bridge layout, ownership and ordered frame contract passed\n";
}
