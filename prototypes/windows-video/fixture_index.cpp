#include "fixture_index.hpp"

#include <array>
#include <charconv>
#include <fstream>
#include <limits>
#include <stdexcept>
#include <string_view>
#include <system_error>
#include <utility>

namespace windows_video {
namespace {

constexpr std::size_t max_index_bytes = 256 * 1024;
constexpr std::size_t max_fixture_bytes = 32 * 1024 * 1024;
constexpr std::size_t max_frames = 1200;
constexpr std::uint64_t max_qpc = std::numeric_limits<std::int64_t>::max();
constexpr std::uint64_t max_qpc_frequency = 1'000'000'000'000;
constexpr std::uint64_t units_per_second = 10'000'000;
constexpr std::uint64_t max_seconds = 20;
constexpr std::string_view index_version = "stream-io-fixture-index,1";
constexpr std::string_view metadata_header = "run_id,stream_epoch,qpc_frequency,pattern_start_qpc";
constexpr std::string_view frame_header =
    "frame_id,byte_offset,byte_length,acquire_start_qpc,acquire_return_qpc,"
    "source_update_qpc,pts_100ns";

std::vector<char> read_bounded(const std::filesystem::path& path, std::size_t limit,
                               const std::string& kind) {
    std::error_code status_error;
    if (!std::filesystem::is_regular_file(path, status_error)) {
        throw std::runtime_error(kind + " path must name a readable regular file");
    }

    std::ifstream input(path, std::ios::binary | std::ios::ate);
    const auto size = input.tellg();
    if (size <= 0 || size > static_cast<std::streamoff>(limit)) {
        throw std::runtime_error(kind + " size must be 1.." + std::to_string(limit) + " bytes");
    }

    std::vector<char> bytes(static_cast<std::size_t>(size));
    input.seekg(0);
    if (!input.read(bytes.data(), static_cast<std::streamsize>(bytes.size())) ||
        input.peek() != std::char_traits<char>::eof() || input.bad() || !input.eof()) {
        throw std::runtime_error("could not read " + kind + " at its recorded size");
    }
    return bytes;
}

class IndexLines {
public:
    explicit IndexLines(std::string_view contents) : contents_(contents) {}

    bool has_next() const { return !contents_.empty(); }

    std::string_view next() {
        ++line_;
        const auto newline = contents_.find('\n');
        if (newline == std::string_view::npos) {
            reject("expected a line ending");
        }

        auto value = contents_.substr(0, newline);
        contents_.remove_prefix(newline + 1);
        if (!value.empty() && value.back() == '\r') {
            value.remove_suffix(1);
        }
        return value;
    }

    void expect(std::string_view expected) {
        if (next() != expected) {
            reject("expected " + std::string(expected));
        }
    }

    template <std::size_t count>
    std::array<std::string_view, count> fields() {
        auto line = next();
        std::array<std::string_view, count> result{};
        for (std::size_t i = 0; i + 1 < count; ++i) {
            const auto comma = line.find(',');
            if (comma == std::string_view::npos) {
                reject("expected " + std::to_string(count) + " comma-separated fields");
            }
            result[i] = line.substr(0, comma);
            line.remove_prefix(comma + 1);
        }
        if (line.find(',') != std::string_view::npos) {
            reject("expected " + std::to_string(count) + " comma-separated fields");
        }
        result.back() = line;
        return result;
    }

    std::uint64_t number(std::string_view field, std::string_view name) const {
        std::uint64_t value = 0;
        const auto end = field.data() + field.size();
        const auto parsed = std::from_chars(field.data(), end, value);
        if (parsed.ec != std::errc{} || parsed.ptr != end ||
            (field.size() > 1 && field.front() == '0')) {
            reject(std::string(name) + " must be a canonical uint64 decimal");
        }
        return value;
    }

    [[noreturn]] void reject(const std::string& reason) const {
        throw std::runtime_error("index line " + std::to_string(line_) + ": " + reason);
    }

private:
    std::string_view contents_;
    std::size_t line_ = 0;
};

bool valid_run_id(std::string_view value) {
    constexpr std::string_view characters =
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
    return !value.empty() && value.size() <= 64 &&
           value.find_first_not_of(characters) == std::string_view::npos;
}

std::size_t start_code_length(std::string_view bytes, std::size_t position) {
    const auto remaining = bytes.size() - position;
    if (remaining < 3 || bytes[position] != 0 || bytes[position + 1] != 0) {
        return 0;
    }
    if (bytes[position + 2] == 1) {
        return 3;
    }
    return remaining >= 4 && bytes[position + 2] == 0 && bytes[position + 3] == 1 ? 4 : 0;
}

void validate_access_unit(std::string_view bytes, bool first, const IndexLines& index) {
    std::size_t delimiter = 0;
    bool saw_sps = false;
    bool saw_ordered_pps = false;
    unsigned picture_type = 0;

    while (delimiter < bytes.size()) {
        const auto prefix = start_code_length(bytes, delimiter);
        if (prefix == 0) {
            index.reject("access unit must begin with an Annex B start code");
        }
        const auto header = delimiter + prefix;
        if (header == bytes.size()) {
            index.reject("Annex B start code has no NAL header");
        }

        const auto nal_header = static_cast<unsigned char>(bytes[header]);
        const auto type = nal_header & 0x1fu;
        const bool supported_type = type == 1 || (type >= 5 && type <= 12);
        if ((nal_header & 0x80u) != 0 || !supported_type) {
            index.reject("unsupported Annex B NAL header");
        }

        // A valid header is nonzero and cannot start another delimiter.
        auto next = header + 1;
        while (next < bytes.size() && start_code_length(bytes, next) == 0) {
            ++next;
        }
        auto end = next;
        while (end > header + 1 && bytes[end - 1] == 0) {
            --end;
        }
        if (end == header + 1 && type != 10 && type != 11) {
            index.reject("NAL unit has no payload bytes");
        }

        if (type == 7) {
            saw_sps = true;
        } else if (type == 8 && saw_sps) {
            saw_ordered_pps = true;
        } else if (type == 1 || type == 5) {
            if (picture_type != 0 && picture_type != type) {
                index.reject("access unit mixes IDR and non-IDR slices");
            }
            if (type == 5 && !saw_ordered_pps) {
                index.reject("IDR requires SPS then PPS before its slices in the same access unit");
            }
            picture_type = type;
        }
        delimiter = next;
    }

    if (picture_type == 0 || (first && picture_type != 5)) {
        index.reject(first ? "first access unit must contain an IDR" :
                             "access unit must contain a picture slice");
    }
}

Frame parse_frame(IndexLines& index, const Fixture& fixture,
                  std::size_t offset, std::size_t fixture_size) {
    const auto fields = index.fields<7>();
    const auto id = index.number(fields[0], "frame_id");
    const auto byte_offset = index.number(fields[1], "byte_offset");
    const auto length = index.number(fields[2], "byte_length");
    const auto start = index.number(fields[3], "acquire_start_qpc");
    const auto finish = index.number(fields[4], "acquire_return_qpc");
    const auto update = index.number(fields[5], "source_update_qpc");
    const auto pts = index.number(fields[6], "pts_100ns");

    if (byte_offset != offset) {
        index.reject("byte_offset must immediately follow the previous access unit, starting at zero");
    }
    if (length == 0 || length > fixture_size - offset) {
        index.reject("byte_length exceeds the remaining fixture or is zero");
    }
    if (id == 0) {
        index.reject("frame_id must be positive");
    }
    if (start > finish || finish > max_qpc || update == 0 || update > finish ||
        update < fixture.pattern_start_qpc) {
        index.reject("invalid acquisition or source update QPC");
    }

    const auto delta = update - fixture.pattern_start_qpc;
    const auto frequency = fixture.qpc_frequency;
    if (delta > max_seconds * frequency) {
        index.reject("source update is beyond the 20-second fixture window");
    }
    // The frequency cap keeps fraction * units_per_second within uint64.
    const auto fraction = delta % frequency;
    const auto expected_pts = delta / frequency * units_per_second +
                              fraction * units_per_second / frequency;
    if (pts != expected_pts) {
        index.reject("pts_100ns must equal the QPC-derived PTS");
    }
    if (!fixture.frames.empty()) {
        const auto& previous = fixture.frames.back();
        if (id <= previous.id || update <= previous.source_update_qpc || pts <= previous.pts_100ns) {
            index.reject("frame IDs, source update QPCs and PTSs must strictly increase");
        }
        if (start < previous.acquire_return_qpc) {
            index.reject("acquisition calls must be ordered and cannot overlap");
        }
    }

    return {id, offset, static_cast<std::size_t>(length), start, finish, update, pts};
}

Fixture parse_header(IndexLines& index) {
    index.expect(index_version);
    index.expect(metadata_header);
    const auto metadata = index.fields<4>();
    if (!valid_run_id(metadata[0])) {
        index.reject("run_id must contain 1..64 ASCII letters, digits, underscores or hyphens");
    }
    const auto epoch = index.number(metadata[1], "stream_epoch");
    const auto frequency = index.number(metadata[2], "qpc_frequency");
    const auto origin = index.number(metadata[3], "pattern_start_qpc");
    if (frequency == 0 || frequency > max_qpc_frequency || origin > max_qpc) {
        index.reject("invalid QPC frequency or pattern start");
    }
    index.expect(frame_header);
    return {std::string(metadata[0]), epoch, frequency, origin, {}, {}};
}

void parse_frames(IndexLines& index, Fixture& fixture, std::string_view annex_b) {
    std::size_t offset = 0;
    while (index.has_next()) {
        if (fixture.frames.size() == max_frames) {
            throw std::runtime_error("index contains more than 1200 access units");
        }
        const auto frame = parse_frame(index, fixture, offset, annex_b.size());
        validate_access_unit(annex_b.substr(offset, frame.length), fixture.frames.empty(), index);
        fixture.frames.push_back(frame);
        offset += frame.length;
    }
    if (fixture.frames.empty() || offset != annex_b.size()) {
        throw std::runtime_error("index must cover the entire fixture with at least one access unit");
    }
}

std::string_view bytes_view(const std::vector<char>& bytes) {
    return {bytes.data(), bytes.size()};
}

}  // namespace

Fixture load_fixture(const std::filesystem::path& index_path,
                     const std::filesystem::path& annex_b_path) {
    const auto index_bytes = read_bounded(index_path, max_index_bytes, "index");
    IndexLines index(bytes_view(index_bytes));
    auto fixture = parse_header(index);
    auto annex_b = read_bounded(annex_b_path, max_fixture_bytes, "fixture");
    parse_frames(index, fixture, bytes_view(annex_b));
    fixture.annex_b = std::move(annex_b);
    return fixture;
}

Fixture load_fixture_bytes(std::string_view index_bytes, std::vector<char> annex_b) {
    if (index_bytes.empty() || index_bytes.size() > max_index_bytes) {
        throw std::runtime_error("index size must be 1..262144 bytes");
    }
    if (annex_b.empty() || annex_b.size() > max_fixture_bytes) {
        throw std::runtime_error("fixture size must be 1..33554432 bytes");
    }
    IndexLines index(index_bytes);
    auto fixture = parse_header(index);
    parse_frames(index, fixture, bytes_view(annex_b));
    fixture.annex_b = std::move(annex_b);
    return fixture;
}

std::string format_fixture_index(const Fixture& fixture) {
    if (!valid_run_id(fixture.run_id)) {
        throw std::runtime_error("run_id must contain 1..64 ASCII letters, digits, underscores or hyphens");
    }
    if (fixture.frames.empty() || fixture.frames.size() > max_frames) {
        throw std::runtime_error("index must contain 1..1200 access units");
    }
    if (fixture.annex_b.empty() || fixture.annex_b.size() > max_fixture_bytes) {
        throw std::runtime_error("fixture size must be 1..33554432 bytes");
    }

    std::string result(index_version);
    result += '\n';
    result += metadata_header;
    result += '\n';
    result += fixture.run_id;
    for (const auto value : {fixture.stream_epoch, fixture.qpc_frequency,
                             fixture.pattern_start_qpc}) {
        result += ',';
        result += std::to_string(value);
    }
    result += '\n';
    result += frame_header;
    result += '\n';
    for (const auto& frame : fixture.frames) {
        const std::array<std::uint64_t, 7> values{
            frame.id, frame.offset, frame.length, frame.acquire_start_qpc,
            frame.acquire_return_qpc, frame.source_update_qpc, frame.pts_100ns};
        for (std::size_t i = 0; i < values.size(); ++i) {
            if (i != 0) {
                result += ',';
            }
            result += std::to_string(values[i]);
        }
        result += '\n';
    }

    // Validate the exact output with reader rules; do not copy the large payload.
    IndexLines index(result);
    auto parsed = parse_header(index);
    parse_frames(index, parsed, bytes_view(fixture.annex_b));
    return result;
}

}  // namespace windows_video
