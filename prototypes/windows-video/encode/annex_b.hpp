#pragma once

#include <cstddef>
#include <string_view>

namespace windows_video {

struct AnnexBMarkers {
    bool sps = false;
    bool pps = false;
    bool idr = false;
    bool non_idr = false;
};

inline std::size_t annex_b_prefix(std::string_view bytes, std::size_t position) {
    const auto remaining = bytes.size() - position;
    if (remaining < 3 || bytes[position] != 0 || bytes[position + 1] != 0) {
        return 0;
    }
    if (bytes[position + 2] == 1) {
        return 3;
    }
    return remaining >= 4 && bytes[position + 2] == 0 && bytes[position + 3] == 1 ? 4 : 0;
}

// Only inspect the start of a progressive 1080p Main-profile slice. The
// unsigned Exp-Golomb codes for first_mb_in_slice (0..8159) and slice_type
// (0..9) fit in 32 bits and cannot contain two consecutive zero bytes, so
// these fields need no emulation-prevention removal. Reject B and SP/SI.
inline bool live_slice(std::string_view bytes, bool idr) {
    unsigned position = 0;
    const auto bit = [&]() -> int {
        if (position / 8 >= bytes.size()) return -1;
        const auto byte = static_cast<unsigned char>(bytes[position / 8]);
        const auto shift = 7 - position % 8;
        ++position;
        return (byte >> shift) & 1;
    };
    const auto ue = [&]() -> int {
        unsigned zeros = 0;
        int b = 0;
        while ((b = bit()) == 0) {
            if (++zeros > 12) return -1;
        }
        if (b < 0) return -1;
        int value = 1;
        for (unsigned i = 0; i < zeros; ++i) {
            b = bit();
            if (b < 0) return -1;
            value = value * 2 + b;
        }
        return value - 1;
    };
    const auto block = ue();
    if (block < 0 || block >= 120 * 68) return false;
    const auto type = ue();
    return type == 2 || type == 7 || (!idr && (type == 0 || type == 5));
}

// Check the NAL framing of an MFVideoFormat_H264 sample. The negotiated media subtype
// defines the sample as one picture. This scan does not decode or count slices.
inline bool check_annex_b_sample(std::string_view bytes, bool first, AnnexBMarkers& markers,
                                 bool live = false) {
    markers = {};
    std::size_t position = 0;
    bool ordered_pps = false;
    while (position < bytes.size()) {
        const auto prefix = annex_b_prefix(bytes, position);
        const auto header = position + prefix;
        if (!prefix || header == bytes.size()) {
            return false;
        }
        const auto value = static_cast<unsigned char>(bytes[header]);
        const auto type = value & 0x1fu;
        if ((value & 0x80u) != 0 || !(type == 1 || (type >= 5 && type <= 12))) {
            return false;
        }
        if (type == 5 && !ordered_pps) {
            return false;
        }
        ordered_pps |= type == 8 && markers.sps;
        markers.sps |= type == 7;
        markers.pps |= type == 8;
        markers.idr |= type == 5;
        markers.non_idr |= type == 1;

        position = header + 1;
        const auto payload = position;
        while (position < bytes.size() && annex_b_prefix(bytes, position) == 0) {
            ++position;
        }
        auto payload_end = position;
        while (payload_end > payload && bytes[payload_end - 1] == 0) {
            --payload_end;
        }
        if (payload_end == payload && type != 10 && type != 11) {
            return false;
        }
        if (live) {
            if (type == 7 && bytes[payload] != 77) return false; // Main profile
            if ((type == 1 || type == 5) &&
                !live_slice(bytes.substr(payload, payload_end - payload), type == 5)) {
                return false;
            }
        }
    }
    return first ? markers.idr && !markers.non_idr : markers.idr != markers.non_idr;
}

} // namespace windows_video
