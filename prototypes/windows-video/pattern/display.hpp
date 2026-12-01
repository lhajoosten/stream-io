#pragma once

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

#include <optional>
#include <string>
#include <vector>

namespace windows_video {

struct PatternOutput {
    std::wstring device;
    DISPLAYCONFIG_SOURCE_MODE source;
    DISPLAYCONFIG_VIDEO_SIGNAL_INFO signal;
    DISPLAYCONFIG_RATIONAL refresh;
    DISPLAYCONFIG_ROTATION rotation;
    std::optional<bool> advanced_color;
    bool available;
    bool dynamic_refresh;
};

std::vector<PatternOutput> active_outputs();
void print_output(const PatternOutput& output);
RECT pattern_output_bounds(const PatternOutput& output);

} // namespace windows_video
