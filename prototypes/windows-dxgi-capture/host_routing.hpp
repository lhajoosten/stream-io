#pragma once

#include <cstdint>
#include <string_view>

namespace host_routing {

constexpr std::uint32_t nvidia_vendor = 0x10de;

struct Luid {
    std::uint32_t high;
    std::uint32_t low;
};

struct Expected {
    std::uint32_t device{};
    Luid luid{};
};

struct Adapter {
    std::uint32_t vendor;
    std::uint32_t device;
    Luid luid;
    bool software;
};

inline bool parse_hex(std::string_view text, std::uint32_t& output) {
    if (text.empty() || text.size() > 8) {
        return false;
    }
    std::uint32_t value = 0;
    for (const char c : text) {
        unsigned digit = 0;
        if (c >= '0' && c <= '9') {
            digit = static_cast<unsigned>(c - '0');
        } else if (c >= 'a' && c <= 'f') {
            digit = static_cast<unsigned>(c - 'a') + 10;
        } else if (c >= 'A' && c <= 'F') {
            digit = static_cast<unsigned>(c - 'A') + 10;
        } else {
            return false;
        }
        value = (value << 4) | digit;
    }
    output = value;
    return true;
}

inline bool parse_expected(std::string_view device, std::string_view luid, Expected& output) {
    if (device.size() != 6 || (device.substr(0, 2) != "0x" && device.substr(0, 2) != "0X") ||
        luid.size() != 17 || luid[8] != ':') {
        return false;
    }
    Expected parsed{};
    if (!parse_hex(device.substr(2), parsed.device) ||
        !parse_hex(luid.substr(0, 8), parsed.luid.high) ||
        !parse_hex(luid.substr(9), parsed.luid.low)) {
        return false;
    }
    output = parsed;
    return true;
}

inline const char* adapter_rejection(const Adapter& actual, const Expected& expected) {
    if (actual.software) {
        return "software-adapter";
    }
    if (actual.vendor != nvidia_vendor) {
        return "host-vendor-not-nvidia";
    }
    if (actual.device != expected.device) {
        return "host-device-mismatch";
    }
    if (actual.luid.high != expected.luid.high || actual.luid.low != expected.luid.low) {
        return "host-luid-mismatch";
    }
    return nullptr;
}

inline const char* output_rejection(bool attached, bool nonempty, bool topology_current) {
    if (!attached) {
        return "output-detached";
    }
    if (!nonempty) {
        return "host-output-empty";
    }
    if (!topology_current) {
        return "host-topology-changed";
    }
    return nullptr;
}

struct OutputIdentity {
    std::uintptr_t monitor;
    std::int32_t left;
    std::int32_t top;
    std::int32_t right;
    std::int32_t bottom;
};

inline bool valid_display(std::string_view display) {
    constexpr std::string_view prefix = "DISPLAY";
    if (display.size() <= prefix.size() || display.size() > prefix.size() + 5 ||
        display.substr(0, prefix.size()) != prefix || display[prefix.size()] == '0') {
        return false;
    }
    for (const char digit : display.substr(prefix.size())) {
        if (digit < '0' || digit > '9') {
            return false;
        }
    }
    return true;
}

inline bool exact_display(std::wstring_view local_name, std::string_view expected) {
    constexpr std::wstring_view prefix = L"\\\\.\\";
    if (!valid_display(expected) || local_name.size() != prefix.size() + expected.size() ||
        local_name.substr(0, prefix.size()) != prefix) {
        return false;
    }
    const auto suffix = local_name.substr(prefix.size());
    for (std::size_t i = 0; i < expected.size(); ++i) {
        if (suffix[i] != static_cast<wchar_t>(expected[i])) {
            return false;
        }
    }
    return true;
}

inline const char* strict_output_rejection(bool attached, bool topology_current,
                                          std::wstring_view local_name, std::string_view display,
                                          const OutputIdentity& current,
                                          const OutputIdentity& original) {
    if (const auto* stage = output_rejection(
            attached, current.right > current.left && current.bottom > current.top,
            topology_current)) {
        return stage;
    }
    if (!exact_display(local_name, display)) {
        return "host-display-mismatch";
    }
    if (current.monitor == 0 || current.monitor != original.monitor ||
        current.left != original.left || current.top != original.top ||
        current.right != original.right || current.bottom != original.bottom) {
        return "host-output-changed";
    }
    return nullptr;
}

} // namespace host_routing
