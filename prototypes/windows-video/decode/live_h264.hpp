#pragma once

#include "../encode/annex_b.hpp"
#include "../pattern/pattern.hpp"

#include <cstdint>

namespace windows_video::decode_fixture::live {

// 1440p120 needs 1,728,000 macroblocks/s. Both 2880-wide profiles
// exceed the 2,073,600 macroblocks/s limit of level 5.2.
constexpr std::uint32_t h264_level = pattern_height > 1440 ? 60 :
    pattern_rate == 120 ? 52 : pattern_height == 1440 ? 51 : 42;
constexpr std::uint32_t mb_columns = pattern_width / 16;
constexpr std::uint32_t mb_rows = (pattern_height + 15) / 16;

// Main level 4.2 cannot carry either high bitrate override. Require
// level 5.1 on 1080p overrides on both sides, including later SPS units.
constexpr std::uint32_t display_level(bool override_bitrate) {
    return override_bitrate && pattern_height == 1080 ? 51 : h264_level;
}

// A bounded prefix reader for the expected Main-profile encoder. The Windows
// MFT still owns full syntax/codec validation. Never allocate from an RBSP field.
class Bits {
public:
    explicit Bits(std::string_view payload) : bytes_(payload) {}

    std::uint32_t take(unsigned count = 1) {
        std::uint32_t value = 0;
        while (count--) {
            if (!left_) {
                if (zeros_ == 2 && !bytes_.empty() && bytes_.front() == 3) {
                    bytes_.remove_prefix(1);
                    require(!bytes_.empty() && static_cast<unsigned char>(bytes_.front()) <= 3);
                    zeros_ = 0;
                }
                require(!bytes_.empty());
                byte_ = static_cast<unsigned char>(bytes_.front());
                bytes_.remove_prefix(1);
                zeros_ = byte_ ? 0 : zeros_ + 1;
                left_ = 8;
            }
            value = (value << 1) | ((byte_ >> --left_) & 1u);
        }
        return value;
    }

    std::uint32_t ue() {
        unsigned count = 0;
        while (!take()) {
            require(++count < 32);
        }
        return ((1u << count) - 1) + take(count);
    }

    struct Invalid {};
    static void require(bool valid) {
        if (!valid) {
            throw Invalid{};
        }
    }

private:
    std::string_view bytes_;
    unsigned byte_ = 0;
    unsigned left_ = 0;
    unsigned zeros_ = 0;
};

inline void check_sps(Bits bits, bool override_bitrate) {
    Bits::require(bits.take(8) == 77); // Main, 8-bit 4:2:0
    Bits::require((bits.take(8) & 3u) == 0); // reserved_zero_2bits
    const auto level = bits.take(8);
    // Only the default 1080p encoder leaves level selection to the MFT.
    Bits::require((pattern_height == 1080 && !override_bitrate) ||
                  level == display_level(override_bitrate));
    Bits::require(bits.ue() <= 31 && bits.ue() <= 12); // SPS id and log2_max_frame_num_minus4
    const auto poc = bits.ue();
    Bits::require(poc <= 2);
    if (!poc) {
        Bits::require(bits.ue() <= 12);
    } else if (poc == 1) {
        bits.take();
        bits.ue(); // signed offsets have the same encoded length
        bits.ue();
        const auto count = bits.ue();
        Bits::require(count <= 255);
        for (unsigned i = 0; i < count; ++i) {
            bits.ue();
        }
    }
    Bits::require(bits.ue() <= 16); // max_num_ref_frames
    bits.take();
    Bits::require(bits.ue() == mb_columns - 1 && bits.ue() == mb_rows - 1 &&
                  bits.take()); // frame_mbs_only_flag, progressive
    bits.take();
    if constexpr (pattern_height % 16 == 0) {
        Bits::require(!bits.take()); // Visible area fills the coded picture
    } else {
        // Progressive 4:2:0 counts crop offsets in pairs of rows.
        static_assert(pattern_height % 16 == 0 || pattern_height % 16 == 8);
        Bits::require(bits.take() && !bits.ue() && !bits.ue() && !bits.ue() && bits.ue() == 4);
    }
    if (!bits.take()) {
        return; // optional VUI
    }
    if (bits.take()) {
        const auto aspect = bits.take(8);
        if (aspect == 255) {
            const auto width = bits.take(16);
            Bits::require(width && bits.take(16) == width);
        } else {
            Bits::require(aspect <= 1);
        }
    }
    if (bits.take()) {
        bits.take();
    }
    if (bits.take()) {
        bits.take(4);
        if (bits.take()) {
            bits.take(24);
        }
    }
    if (bits.take()) {
        bits.ue();
        bits.ue();
    }
    if (bits.take()) {
        const auto units = bits.take(32);
        const auto scale = bits.take(32);
        Bits::require(units && scale == 2ULL * pattern_rate * units);
        bits.take();
    }
}

// One picture per AU. Check each VCL prefix, including subsequent slices.
// Require raster order and a single start of picture, no B/SP/SI pictures.
inline bool check_picture(std::string_view bytes, bool first, AnnexBMarkers& markers,
                          bool override_bitrate = false) {
    if (!check_annex_b_sample(bytes, first, markers)) {
        return false;
    }
    bool started = false;
    std::uint32_t previous = 0;
    try {
        for (std::size_t pos = 0; pos < bytes.size();) {
            pos += annex_b_prefix(bytes, pos);
            const auto type = bytes[pos++] & 31;
            const auto begin = pos;
            while (pos < bytes.size() && !annex_b_prefix(bytes, pos)) {
                ++pos;
            }
            Bits bits(bytes.substr(begin, pos - begin));
            if (type == 7) {
                Bits::require(!started);
                check_sps(bits, override_bitrate);
            } else if (type == 8) {
                Bits::require(!started && bits.ue() <= 255 && bits.ue() <= 31);
                bits.take(2);
                Bits::require(!bits.ue()); // no slice groups
            } else if (type == 1 || type == 5) {
                const auto block = bits.ue();
                Bits::require(block < mb_columns * mb_rows &&
                              (started ? block > previous : block == 0));
                const auto slice = bits.ue();
                Bits::require(slice == 2 || slice == 7 ||
                              (type == 1 && (slice == 0 || slice == 5)));
                Bits::require(bits.ue() <= 255);
                previous = block;
                started = true;
            }
        }
        return started;
    } catch (const Bits::Invalid&) {
        return false;
    }
}

} // namespace windows_video::decode_fixture::live
