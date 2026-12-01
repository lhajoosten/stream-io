#include "display.hpp"
#include "pattern.hpp"

#include <iostream>
#include <limits>
#include <stdexcept>

namespace windows_video {
namespace {

// Win11 constants documented for QueryDisplayConfig and DISPLAYCONFIG_PATH_INFO.
// The retained MinGW 11.0.1 headers predate these declarations.
constexpr UINT32 refresh_rate_aware = 0x40;
constexpr UINT32 boost_refresh_rate = 0x10;

bool same_adapter(LUID first, LUID second) noexcept {
    return first.HighPart == second.HighPart && first.LowPart == second.LowPart;
}

bool nominal_60(DISPLAYCONFIG_RATIONAL refresh) noexcept {
    const std::uint64_t numerator = refresh.Numerator;
    const std::uint64_t denominator = refresh.Denominator;
    return denominator != 0 && numerator * 10 >= denominator * 599 &&
           numerator * 10 <= denominator * 601;
}

PatternOutput describe(const DISPLAYCONFIG_PATH_INFO& path,
                       const std::vector<DISPLAYCONFIG_MODE_INFO>& modes) {
    DISPLAYCONFIG_SOURCE_DEVICE_NAME name{};
    name.header = {DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, sizeof(name),
                   path.sourceInfo.adapterId, path.sourceInfo.id};
    const LONG name_status = DisplayConfigGetDeviceInfo(&name.header);
    if (name_status != ERROR_SUCCESS) {
        throw std::runtime_error("query-source-name win32=" + std::to_string(name_status));
    }

    DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO color{};
    color.header = {DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, sizeof(color),
                    path.targetInfo.adapterId, path.targetInfo.id};
    PatternOutput output{};
    output.device = name.viewGdiDeviceName;
    output.refresh = path.targetInfo.refreshRate;
    output.rotation = path.targetInfo.rotation;
    output.available = path.targetInfo.targetAvailable != FALSE;
    output.dynamic_refresh = (path.flags & boost_refresh_rate) != 0;
    if (DisplayConfigGetDeviceInfo(&color.header) == ERROR_SUCCESS) {
        output.advanced_color = color.advancedColorEnabled != 0 || color.wideColorEnforced != 0;
    }

    const bool virtual_mode = (path.flags & DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE) != 0;
    const UINT32 source_index =
        virtual_mode ? path.sourceInfo.sourceModeInfoIdx : path.sourceInfo.modeInfoIdx;
    const UINT32 target_index =
        virtual_mode ? path.targetInfo.targetModeInfoIdx : path.targetInfo.modeInfoIdx;
    if (source_index < modes.size()) {
        const auto& mode = modes[source_index];
        if (mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE &&
            mode.id == path.sourceInfo.id && same_adapter(mode.adapterId, path.sourceInfo.adapterId)) {
            output.source = mode.sourceMode;
        }
    }
    if (target_index < modes.size()) {
        const auto& mode = modes[target_index];
        if (mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET &&
            mode.id == path.targetInfo.id && same_adapter(mode.adapterId, path.targetInfo.adapterId)) {
            output.signal = mode.targetMode.targetVideoSignalInfo;
        }
    }
    return output;
}

} // namespace

std::vector<PatternOutput> active_outputs() {
    constexpr UINT32 active_virtual = QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE;
    UINT32 flags = active_virtual | refresh_rate_aware;
    for (unsigned attempt = 0; attempt < 4; ++attempt) {
        UINT32 path_count = 0;
        UINT32 mode_count = 0;
        LONG status = GetDisplayConfigBufferSizes(flags, &path_count, &mode_count);
        if (status == ERROR_SUCCESS) {
            if (path_count == 0) {
                return {};
            }
            std::vector<DISPLAYCONFIG_PATH_INFO> paths(path_count);
            std::vector<DISPLAYCONFIG_MODE_INFO> modes(std::max(mode_count, UINT32{1}));
            status = QueryDisplayConfig(flags, &path_count, paths.data(), &mode_count, modes.data(),
                                        nullptr);
            if (status == ERROR_SUCCESS) {
                modes.resize(mode_count);
                std::vector<PatternOutput> outputs;
                outputs.reserve(path_count);
                for (UINT32 i = 0; i < path_count; ++i) {
                    outputs.push_back(describe(paths[i], modes));
                }
                return outputs;
            }
        }
        if (status == ERROR_INVALID_PARAMETER && flags != active_virtual) {
            flags = active_virtual; // Windows 10 has no dynamic refresh flag.
        } else if (status != ERROR_INSUFFICIENT_BUFFER) {
            throw std::runtime_error("query-display-config win32=" + std::to_string(status));
        }
    }
    throw std::runtime_error("display topology kept changing during enumeration");
}

void print_output(const PatternOutput& output) {
    const auto& source = output.source;
    const auto& signal = output.signal;
    const auto color = output.advanced_color.has_value()
                           ? (*output.advanced_color ? L"on" : L"off")
                           : L"unknown";
    std::wcout << L"output=" << output.device << L" left=" << source.position.x
               << L" top=" << source.position.y << L" desktop=" << source.width << L'x'
               << source.height << L" signal=" << signal.activeSize.cx << L'x'
               << signal.activeSize.cy << L" hz=" << output.refresh.Numerator << L'/'
               << output.refresh.Denominator << L" signal_hz=" << signal.vSyncFreq.Numerator
               << L'/' << signal.vSyncFreq.Denominator << L" rotation=" << output.rotation
               << L" scanline=" << signal.scanLineOrdering << L" advanced_color=" << color
               << L" drr=" << output.dynamic_refresh << L" available=" << output.available << L'\n';
}

RECT pattern_output_bounds(const PatternOutput& output) {
    const auto& source = output.source;
    const auto& signal = output.signal;
    if (!output.available || source.width != pattern_width || source.height != pattern_height ||
        signal.activeSize.cx != pattern_width || signal.activeSize.cy != pattern_height ||
        output.rotation != DISPLAYCONFIG_ROTATION_IDENTITY ||
        signal.scanLineOrdering != DISPLAYCONFIG_SCANLINE_ORDERING_PROGRESSIVE ||
        !nominal_60(output.refresh) || !nominal_60(signal.vSyncFreq) || output.dynamic_refresh ||
        output.advanced_color.value_or(true)) {
        throw std::runtime_error("selected output requires 1920x1080 desktop and signal, "
                                 "progressive landscape, nominal fixed 60 Hz and Advanced Color off");
    }
    if (source.position.x > std::numeric_limits<LONG>::max() - pattern_width ||
        source.position.y > std::numeric_limits<LONG>::max() - pattern_height) {
        throw std::runtime_error("selected output bounds out of range");
    }
    return {source.position.x, source.position.y, source.position.x + pattern_width,
            source.position.y + pattern_height};
}

} // namespace windows_video
