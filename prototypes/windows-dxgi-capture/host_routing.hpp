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

} // namespace host_routing
