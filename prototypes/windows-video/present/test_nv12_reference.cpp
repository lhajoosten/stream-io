#include "nv12_reference.hpp"

#include <cstdio>
#include <cstdlib>

namespace {
using namespace present_reference;

void require(bool condition, const char* message) {
    if (!condition) {
        std::fprintf(stderr, "%s\n", message);
        std::exit(1);
    }
}

std::array<std::uint8_t, 4> pixel(const std::vector<std::uint8_t>& frame,
                                  std::size_t x, std::size_t y) {
    const auto start = (y * width + x) * 4;
    return {frame[start], frame[start + 1], frame[start + 2], frame[start + 3]};
}

}  // namespace

int main() {
    using namespace present_reference;
    require(bgra({16, 128, 128}) == std::array<std::uint8_t, 4>{0, 0, 0, 255}, "studio black");
    require(bgra({235, 128, 128}) == std::array<std::uint8_t, 4>{255, 255, 255, 255}, "studio white");
    require(bgra({63, 102, 240}) == std::array<std::uint8_t, 4>{0, 1, 255, 255}, "BT.709 red");
    require(bgra({32, 240, 118}) == std::array<std::uint8_t, 4>{255, 0, 1, 255}, "BT.709 blue");
    require(bgra({0, 128, 128}) == bgra({16, 128, 128}) &&
            bgra({255, 128, 128}) == bgra({235, 128, 128}), "clip both extremes");

    std::vector<std::uint8_t> src(nv12_size, 128);
    auto* y = src.data();
    auto* uv = y + y_size;
    std::fill_n(y, y_size, std::uint8_t{16});
    std::fill_n(y + visible_height * width, (coded_height - visible_height) * width, std::uint8_t{235});
    for (const std::size_t x : {2, 3, 2 + width, 3 + width}) {
        y[x] = 63;
    }
    uv[2] = 102;
    uv[3] = 240;
    y[(visible_height - 1) * width] = 235;

    std::vector<std::uint8_t> dst;
    require(convert(src, dst) && dst.size() == bgra_size, "exact visible frame size");
    require(pixel(dst, 0, 0) == bgra({16, 128, 128}), "top-down origin");
    require(pixel(dst, 0, visible_height - 1) == bgra({235, 128, 128}) &&
            pixel(dst, 1, visible_height - 1) == bgra({16, 128, 128}), "crop before coded padding");
    require(pixel(dst, 2, 0) == bgra({63, 102, 240}) &&
            pixel(dst, 3, 1) == bgra({63, 102, 240}) &&
            pixel(dst, 2, 2) == bgra({16, 128, 128}), "one UV pair per 2x2 luma region");
    require(!is_fixture(src), "ordinary NV12 is not the synthetic fixture");
    require(!convert(src, src), "input cannot alias output");
    dst.assign(1, 42);
    src.pop_back();
    require(!convert(src, dst) && dst == std::vector<std::uint8_t>{42}, "short cannot mutate output");
    src.resize(nv12_size + 1);
    require(!convert(src, dst) && dst == std::vector<std::uint8_t>{42}, "extra cannot mutate output");
    std::puts("NV12 reference color, 2x2 chroma, top-down and visible crop passed");
}
