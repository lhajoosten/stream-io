#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>

#include "owned_window.hpp"

#include <cstdio>
#include <filesystem>
#include <fstream>
#include <string_view>
#include <system_error>
#include <vector>

namespace {
using namespace present_reference;

constexpr int usage_error = 2;
constexpr int invalid_fixture = 3;
constexpr int window_error = 4;

bool read_fixture(const std::filesystem::path& path, std::vector<std::uint8_t>& bytes) {
    std::error_code error;
    if (!std::filesystem::is_regular_file(path, error) ||
        std::filesystem::file_size(path, error) != nv12_size || error) {
        return false;
    }
    bytes.resize(nv12_size);
    std::ifstream input(path, std::ios::binary);
    return input.read(reinterpret_cast<char*>(bytes.data()),
                      static_cast<std::streamsize>(bytes.size())) &&
           input.peek() == std::char_traits<char>::eof() && input.eof() && !input.bad() &&
           is_fixture(bytes);
}

}  // namespace

int wmain(int argc, wchar_t** argv) {
    std::uint32_t duration = 0;
    const bool headless = argc == 3 && std::wstring_view(argv[1]) == L"--check-fixture";
    const bool visible = argc == 4 && std::wstring_view(argv[1]) == L"--show-fixture" &&
                         parse_duration(std::wstring_view(argv[3]), duration);
    if (!headless && !visible) {
        std::fputs("usage: video-present --check-fixture FILE or --show-fixture FILE MILLISECONDS\n", stderr);
        return usage_error;
    }
    std::vector<std::uint8_t> input;
    std::vector<std::uint8_t> pixels;
    if (!read_fixture(argv[2], input) || !convert(input, pixels)) {
        std::fputs("stage=invalid-synthetic-fixture\n", stderr);
        return invalid_fixture;
    }
    if (visible && !show_owned_frame(pixels, duration)) {
        std::fputs("stage=owned-window-blit-failed\n", stderr);
        return window_error;
    }
    std::printf("ok scope=%s coded=1920x1088 visible=1920x1080 cpu_bgra_bytes=%zu\n",
                visible ? "synthetic-gdi-blit" : "headless-synthetic-conversion", pixels.size());
    return 0;
}
