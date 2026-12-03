#include "../pattern/pattern.hpp"

#include <cstdio>
#include <exception>

#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif

int main() {
#ifdef _WIN32
    if (_setmode(_fileno(stdout), _O_BINARY) == -1) {
        return 1;
    }
#endif
    // PatternFrame stores 0x00RRGGBB natively; BGRX byte order needs little endian.
    const std::uint32_t byte_order = 1;
    if (*reinterpret_cast<const unsigned char*>(&byte_order) != 1) {
        std::fputs("BGRX exporter requires little-endian storage\n", stderr);
        return 1;
    }
    try {
        using namespace windows_video;
        PatternFrame pattern(pattern_width, pattern_height);
        constexpr auto pixels = static_cast<std::size_t>(pattern_width) * pattern_height;
        for (std::uint32_t tick = 0; tick < pattern_rate; ++tick) {
            pattern.draw(tick);
            if (std::fwrite(pattern.pixels(), sizeof(std::uint32_t), pixels, stdout) != pixels) {
                std::fputs("could not write complete synthetic frame\n", stderr);
                return 1;
            }
        }
        return std::fflush(stdout) == 0 ? 0 : 1;
    } catch (const std::exception& error) {
        std::fprintf(stderr, "synthetic pattern: %s\n", error.what());
        return 1;
    }
}
