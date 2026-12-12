// Hosted Windows smoke for the real control pipe only. No UI, capture,
// adapters, Media Foundation, executable launch, profile or network.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "share_owner.hpp"

#include <cstdio>

namespace {

using namespace windows_video;
using namespace windows_video::display::share;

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

void exercise() {
    for (bool extra : {false, true}) {
        Channel channel;
        channel.send("VIEW1 01234567");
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
        channel.send("VIEW1 invalid-peer-hex\n");
        rejects("share-control-format", [] { (void)Supervisor{}; });
    }
    {
        Channel channel;
        channel.send("VIEW1 ");
        channel.disconnect();
        rejects("share-control-ended", [] { (void)Supervisor{}; });
    }

    {
        Channel channel;
        channel.send("PLAY1 0123456789ABCDEF\n");
        const Supervisor supervisor(ShareDuration::session);
        require(supervisor.duration() == ShareDuration::session &&
                supervisor.hint() == "0123456789ABCDEF");
        supervisor.verify();
    }
    {
        Channel channel;
        channel.send("VIEW1 0123456789ABCDEF\n");
        rejects("share-control-format", [] { (void)Supervisor{ShareDuration::session}; });
    }
    {
        Channel channel;
        channel.send("PLAY1 0123456789ABCDEF\n");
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
