#include "fixture_index.hpp"

#include <exception>
#include <iostream>

#ifdef _WIN32
int wmain(int argc, wchar_t** argv) {
#else
int main(int argc, char** argv) {
#endif
    if (argc != 3) {
        std::cerr << "usage: fixture-check <index.csv> <fixture.h264>\n";
        return 2;
    }

    try {
        const auto fixture = windows_video::load_fixture(argv[1], argv[2]);
        std::cout << "ok run_id=" << fixture.run_id << " stream_epoch=" << fixture.stream_epoch
                  << " frames=" << fixture.frames.size() << " bytes=" << fixture.annex_b.size()
                  << '\n';
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "error: " << error.what() << '\n';
        return 1;
    }
}
