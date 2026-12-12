// Hosted Windows smoke for the control pipe and generated descriptors. No UI, capture,
// adapters, Media Foundation, executable launch, profile or network.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "display_capture.hpp"
#include "share_owner.hpp"

#include <cstdio>

namespace {

using namespace windows_video;
using namespace windows_video::display::share;

#ifdef STREAM_IO_DESKTOP_1440
constexpr bool experimental = true;
#else
constexpr bool experimental = false;
#endif

void require(bool ok) {
    if (!ok) throw std::runtime_error("unexpected share guard result");
}

// Redirect stdin only in the short-lived test process and restore it
// before closing our read handle. All bytes are generated test markers.
class Channel {
public:
    Channel() {
        require(CreatePipe(&read_, &write_, nullptr, 0) != FALSE);
        if (!SetStdHandle(STD_INPUT_HANDLE, read_)) {
            CloseHandle(write_);
            CloseHandle(read_);
            throw std::runtime_error("test pipe");
        }
    }

    Channel(const Channel&) = delete;
    Channel& operator=(const Channel&) = delete;
    ~Channel() {
        SetStdHandle(STD_INPUT_HANDLE, saved_);
        if (write_) CloseHandle(write_);
        CloseHandle(read_);
    }

    void send(std::string_view text) const {
        DWORD sent = 0;
        require(WriteFile(write_, text.data(), static_cast<DWORD>(text.size()), &sent, nullptr)
                && sent == text.size());
    }

    void disconnect() {
        require(CloseHandle(write_) != FALSE);
        write_ = nullptr;
    }

private:
    HANDLE saved_ = GetStdHandle(STD_INPUT_HANDLE);
    HANDLE read_{};
    HANDLE write_{};
};

template<class Check>
void rejects(std::string_view stage, Check verify) {
    try {
        verify();
    } catch (const Failure& error) {
        require(stage == error.stage);
        return;
    }
    throw std::runtime_error("expected share guard rejection");
}

void check_desktop_descriptors() {
    using namespace windows_video::display;
    DXGI_OUTPUT_DESC1 screen{};
    screen.DesktopCoordinates = {-2560, -180, 0, 1260};
    screen.Rotation = DXGI_MODE_ROTATION_IDENTITY;
    screen.ColorSpace = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
    screen.BitsPerColor = 8;
    require(upright_sdr(screen));
    const auto source = source_size(identity(screen), Purpose::share).value();
    const auto content = desktop_content(source);
    require(content.InputWidth == 2560 && content.InputHeight == 1440 &&
            content.OutputWidth == pattern_width &&
            content.OutputHeight == pattern_height &&
            content.InputFrameRate.Numerator == pattern_rate && content.InputFrameRate.Denominator == 1 &&
            content.OutputFrameRate.Numerator == pattern_rate && content.OutputFrameRate.Denominator == 1);
    const auto full = full_rect(source);
    const auto target = full_rect(encoded_size);
    require(!full.left && !full.top && full.right == 2560 && full.bottom == 1440 &&
            !target.left && !target.top && target.right == pattern_width && target.bottom == pattern_height);
    const auto picture = picture_rect();
    require(picture.left == (pattern_height == 1600 ? 32 : 0) &&
            picture.top == (pattern_height == 1800 ? 90 : pattern_height == 1600 ? 8 : 0) &&
            picture.left == target.right - picture.right &&
            picture.top == target.bottom - picture.bottom &&
            (picture.right - picture.left) * 9 == (picture.bottom - picture.top) * 16);
    D3D11_TEXTURE2D_DESC texture{};
    texture.Width = 2560;
    texture.Height = 1440;
    texture.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    texture.MipLevels = texture.ArraySize = texture.SampleDesc.Count = 1;
    require(matches_source(texture, source) &&
            matches_source(texture, encoded_size) == (pattern_height == 1440));
    texture.Width = 1920;
    texture.Height = 1080;
    require(!matches_source(texture, source) && matches_source(texture, encoded_size) == !experimental);
    texture.Format = DXGI_FORMAT_NV12;
    require(!matches_source(texture, encoded_size));
    screen.BitsPerColor = 10;
    require(!upright_sdr(screen));
    screen.BitsPerColor = 8;
    screen.ColorSpace = DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
    require(!upright_sdr(screen));
    screen.ColorSpace = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
    screen.Rotation = DXGI_MODE_ROTATION_ROTATE90;
    require(!upright_sdr(screen));
}

void exercise() {
    check_desktop_descriptors();
    const encoder::Streams original{0, 0, share_preset};
    require(original.fixed_level() == experimental &&
            original.verify_bitrate() == (pattern_rate == 120));
    for (const auto bps : {120'000'000u, 240'000'000u}) {
        const encoder::Streams streams{0, 0, {"Desktop override", bps}};
        require(streams.verify_bitrate() && streams.fixed_level() &&
                streams.level() == (pattern_height > 1440 ? 60u : pattern_rate == 120 ? 52u : 51u));
    }
    constexpr auto trial = pattern_rate == 120
        ? (pattern_height == 1440 ? "H1415 " : pattern_height == 1600 ? "H1615 " : "H1815 ")
        : (experimental ? "QHD15 " : "VIEW1 ");
    constexpr auto session = pattern_rate == 120
        ? (pattern_height == 1440 ? "H1465 " : pattern_height == 1600 ? "H1665 " : "H1865 ")
        : (experimental ? "QHD65 " : "PLAY1 ");
    for (bool extra : {false, true}) {
        Channel channel;
        channel.send(trial);
        channel.send("01234567");
        channel.send("89ABCDEF\n");
        const Supervisor supervisor;
        require(supervisor.hint() == "0123456789ABCDEF");
        supervisor.verify();
        if (extra) {
            channel.send("X");
            rejects("share-control-extra", [&] { supervisor.verify(); });
        } else {
            channel.disconnect();
            rejects("share-control-ended", [&] { supervisor.verify(); });
        }
    }
    {
        Channel channel;
        channel.send(trial);
        channel.send("invalid-peer-hex\n");
        rejects("share-control-format", [] { (void)Supervisor{}; });
    }
    {
        Channel channel;
        channel.send(trial);
        channel.disconnect();
        rejects("share-control-ended", [] { (void)Supervisor{}; });
    }

    {
        Channel channel;
        channel.send(session);
        channel.send("0123456789ABCDEF\n");
        const Supervisor supervisor(ShareDuration::session);
        require(supervisor.duration() == ShareDuration::session &&
                supervisor.hint() == "0123456789ABCDEF");
        supervisor.verify();
    }
    {
        Channel channel;
        channel.send(trial);
        channel.send("0123456789ABCDEF\n");
        rejects("share-control-format", [] { (void)Supervisor{ShareDuration::session}; });
    }
    {
        Channel channel;
        channel.send(session);
        channel.send("0123456789ABCDEF\n");
        rejects("share-control-format", [] { (void)Supervisor{}; });
    }
    {
        Channel channel;
        channel.send(experimental ? "VIEW1 " : "QHD15 ");
        channel.send("0123456789ABCDEF\n");
        rejects("share-control-format", [] { (void)Supervisor{}; });
    }
    Consent prompt(10);
    prompt.approve(30'010);
    require(prompt.status(30'010) == State::failed);
    Consent owner(10);
    owner.approve(30'009);
    require(owner.status(30'009) == State::sharing);
    owner.cancel();
    owner.approve(30'011);
    require(owner.status(30'011) == State::cancelled);
}

} // namespace

int main() {
    try {
        exercise();
        std::puts("Supervised display control pipe and mock approval passed");
        return 0;
    } catch (...) {
        std::fputs("Display supervisor check failed\n", stderr);
        return 1;
    }
}
