#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <objbase.h>
#include "../../../apps/laptop/tests/windows-shell/hosted-win32.hpp"

#include <chrono>
#include <iostream>
#include <iterator>
#include <thread>

namespace {
using namespace hosted_win32;
using namespace std::chrono_literals;
using Clock = std::chrono::steady_clock;

struct Fixture {
    std::wstring_view mode;
    const wchar_t* image;
    const wchar_t* root_key;
    const wchar_t* root_prefix;
    std::string_view phases;
    bool wry;
};

constexpr Fixture native{
    L"native", L"native-pane-four.exe", L"STREAM_IO_NATIVE_PANE_ROOT", L"stream-io-native-pane-",
    "entered\nabi_and_decode_entered\ndecoded_and_released\nui_thread_entered\nclass_register_entered\nclass_registered\n"
    "parent_create_entered\nparent_created\npane_create_entered\npane_created\nshow_entered\nshown\n"
    "paint_0_entered\npaint_0\nsame_frame_repaint_entered\nsame_frame_repaint_two_acks_one_unique\n"
    "paint_333333_entered\npaint_333333\npaint_666666_entered\npaint_666666\npaint_1000000_entered\npaint_1000000\n"
    "pane_close_entered\npane_closed\nparent_close_entered\nowned_windows_closed\n", false,
};
constexpr Fixture clip{
    L"clip", L"stream_io_pane_clip.exe", L"STREAM_IO_WRY_PANE_ROOT", L"stream-io-wry-pane-",
    "entered\nruntime_ready\ndecode_entered\ndecoded_and_released\nnative_windows_entered\nnative_windows_ready\n"
    "webview_build_entered\nwebview_built\nshow_entered\ncard_wait_entered\ncard_ready\ninitial_layout_entered\n"
    "initial_layout_ready\npaint_0_entered\npaint_0\nresize_entered\nresized_layout_ready\npaint_333333_entered\n"
    "paint_333333\nminimize_entered\nminimized\nrestore_entered\nrestored_layout_ready\npaint_666666_entered\n"
    "paint_666666\npaint_1000000_entered\npaint_1000000\nstop_entered\nstopped\nrestart_entered\nrestart_painted\n"
    "webview_drop_entered\nwebview_dropped\nnative_close_entered\nowned_handles_closed\nreceipt_written\n", true,
};
constexpr Fixture geometry{
    L"geometry", L"stream_io_geometry.exe", L"STREAM_IO_GEOMETRY_ROOT", L"stream-io-geometry-",
    "entered\nruntime_ready\nnative_windows_ready\nwebview_build_entered\nwebview_built\ncard_wait_entered\n"
    "card_ready\ninitial_layout_ready\nresized_layout_ready\nminimized\nrestored_layout_ready\n"
    "webview_drop_entered\nwebview_dropped\nowned_handles_closed\nreceipt_written\n", true,
};

bool plain_directory(DWORD attributes) {
    return attributes != INVALID_FILE_ATTRIBUTES && (attributes & FILE_ATTRIBUTE_DIRECTORY) &&
           !(attributes & FILE_ATTRIBUTE_REPARSE_POINT);
}

struct EnvironmentStringsDeleter {
    void operator()(wchar_t* value) const { FreeEnvironmentStringsW(value); }
};

bool has_webview_override() {
    const std::unique_ptr<wchar_t, EnvironmentStringsDeleter> strings(GetEnvironmentStringsW());
    require(static_cast<bool>(strings), "Could not check for existing WebView2 overrides.");
    for (auto entry = strings.get(); *entry; entry += std::char_traits<wchar_t>::length(entry) + 1) {
        if (_wcsnicmp(entry, L"WEBVIEW2_", 9) == 0) return true;
    }
    return false;
}

void read_exact(HANDLE file, void* data, DWORD size) {
    DWORD count = 0;
    require(ReadFile(file, data, size, &count, nullptr) && count == size, "Incomplete fixture evidence read.");
}

void verify_pe(HANDLE file) {
    IMAGE_DOS_HEADER dos{};
    LARGE_INTEGER start{};
    require(SetFilePointerEx(file, start, nullptr, FILE_BEGIN) != FALSE, "Could not seek in the build image.");
    read_exact(file, &dos, sizeof(dos));
    require(dos.e_magic == IMAGE_DOS_SIGNATURE && dos.e_lfanew >= static_cast<LONG>(sizeof(dos)),
            "Expected an AMD64 PE fixture.");
    start.QuadPart = dos.e_lfanew;
    require(SetFilePointerEx(file, start, nullptr, FILE_BEGIN) != FALSE, "Could not seek to the PE header.");
    DWORD signature = 0;
    IMAGE_FILE_HEADER header{};
    read_exact(file, &signature, sizeof(signature));
    read_exact(file, &header, sizeof(header));
    require(signature == IMAGE_NT_SIGNATURE && header.Machine == IMAGE_FILE_MACHINE_AMD64,
            "Expected an AMD64 PE fixture.");
}

fs::path scratch_directory(const fs::path& parent, const Fixture& fixture) {
    require(plain_directory(GetFileAttributesW(parent.c_str())) && fs::is_empty(parent),
            "Use an existing empty disposable directory with no reparse point.");
    GUID guid{};
    std::array<wchar_t, 39> text{};
    require(SUCCEEDED(CoCreateGuid(&guid)) &&
            StringFromGUID2(guid, text.data(), static_cast<int>(text.size())) != 0,
            "Could not name the fixture scratch directory.");
    std::wstring suffix;
    for (const auto digit : text) {
        if ((digit >= L'0' && digit <= L'9') || (digit >= L'A' && digit <= L'F') ||
            (digit >= L'a' && digit <= L'f')) suffix += digit;
    }
    require(suffix.size() == 32, "Unexpected fixture scratch identifier.");
    const auto root = parent / (fixture.root_prefix + suffix);
    require(fs::create_directory(root), "Could not create a fresh fixture scratch directory.");
    return root;
}

void clean_scratch(const fs::path& root, bool wry) {
    for (int attempt = 0; attempt < (wry ? 25 : 10); ++attempt) {
        const auto attributes = GetFileAttributesW(root.c_str());
        if (attributes == INVALID_FILE_ATTRIBUTES && GetLastError() == ERROR_FILE_NOT_FOUND) return;
        require(plain_directory(attributes), "Refusing cleanup of non-owned fixture scratch.");
        std::error_code error;
        fs::remove_all(root, error);
        if (!error) return;
        std::this_thread::sleep_for(wry ? 200ms : 250ms);
    }
    require(false, "Disposable fixture cleanup did not complete.");
}

std::string read_evidence(const fs::path& root, bool phase, DWORD limit) {
    require(plain_directory(GetFileAttributesW(root.c_str())), "Invalid fixture scratch directory.");
    auto file = file_handle(CreateFileW((root / (phase ? L"phase" : L"receipt")).c_str(), GENERIC_READ,
                                        FILE_SHARE_READ, nullptr, OPEN_EXISTING,
                                        FILE_FLAG_OPEN_REPARSE_POINT, nullptr));
    if (!file && phase && GetLastError() == ERROR_FILE_NOT_FOUND) return {};
    BY_HANDLE_FILE_INFORMATION info{};
    require(file && GetFileInformationByHandle(file.get(), &info) &&
            (info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) == 0 &&
            info.nFileSizeHigh == 0 && info.nFileSizeLow <= limit, "Invalid fixture evidence bounds.");
    std::string text(info.nFileSizeLow, '\0');
    if (!text.empty()) read_exact(file.get(), text.data(), info.nFileSizeLow);
    return text;
}

std::string_view take_line(std::string_view& text) {
    const auto length = text.find('\n');
    require(length != std::string_view::npos, "Incomplete fixture evidence line.");
    const auto line = text.substr(0, length);
    text.remove_prefix(length + 1);
    return line;
}

std::string phase_diagnostic(const Fixture& fixture, std::string_view journal) {
    auto expected = fixture.phases;
    std::string_view last;
    std::string apartments;
    while (!journal.empty()) {
        const auto label = take_line(expected);
        const auto line = take_line(journal);
        if (&fixture == &geometry && (label == "webview_build_entered" || label == "webview_built")) {
            require(line.substr(0, label.size()) == label && line.size() > label.size() &&
                    line[label.size()] == ':', "Unexpected fixture phase.");
            const auto apartment = line.substr(label.size() + 1);
            require(apartment == "sta" || apartment == "non_sta" || apartment == "not_initialized" ||
                    apartment == "query_failed", "Unexpected fixture phase.");
            apartments += " " + std::string(label) + "=" + std::string(apartment);
        } else {
            require(label == line, "Unexpected fixture phase.");
        }
        last = label;
    }
    if (last.empty()) return "Diagnostic phase: no complete child marker.";
    const auto next = expected.empty() ? "process_exit" : take_line(expected);
    return "Diagnostic phase: last=" + std::string(last) + "; next=" + std::string(next) + "." +
           (apartments.empty() ? "" : " COM apartment:" + apartments + ".");
}

void report_phase(const Fixture& fixture, const fs::path& root) {
    try {
        const auto journal = read_evidence(root, true, &fixture == &geometry ? 512 : 1024);
        std::cout << phase_diagnostic(fixture, journal) << '\n';
    } catch (const std::exception&) {
        std::cout << "Diagnostic phase unavailable or invalid.\n";
    }
}

void validate_wry_receipt(const Fixture& fixture, std::string_view receipt, const std::string& runtime,
                          std::chrono::milliseconds elapsed) {
    const auto version = take_line(receipt);
    require(version == "WebView2 " + runtime, "Fixture Evergreen runtime differs from the installed version.");
    const std::regex build_pattern(R"(Wry build_ms=([0-9]{1,5}))");
    std::smatch timing;
    const auto build = std::string(take_line(receipt));
    require(std::regex_match(build, timing, build_pattern), "Missing measured Wry child construction time.");
    const auto construction = std::chrono::milliseconds(std::stoi(timing[1].str()));
    require(construction <= elapsed && elapsed - construction <= 20s,
            "Invalid construction timing or exceeded 20-second fixture budget.");

    const bool combined = &fixture == &clip;
    const std::string rect = R"(\[\d+, \d+, \d+, \d+\])";
    const std::regex bounds(" parent=\\d+x\\d+ web=" + rect + (combined ? " native=" : " swatch=") + rect);
    const auto expect = [&](std::string_view value) {
        require(take_line(receipt) == value, "Invalid Wry receipt evidence.");
    };
    const auto measure = [&](std::string_view stage) {
        auto row = take_line(receipt);
        const auto prefix = "geometry " + std::string(stage);
        require(row.substr(0, prefix.size()) == prefix, "Missing ordered Wry geometry measurement.");
        row.remove_prefix(prefix.size());
        require(std::regex_match(row.begin(), row.end(), bounds), "Invalid Wry geometry measurement.");
    };
    if (!combined) expect("geometry literal card loaded");
    measure("initial");
    measure("resized");
    if (!combined) expect("geometry minimized");
    measure("restored");
    if (combined) {
        measure("restarted");
        expect("PASS combined-fixture painted=4 ordered_pts=0,333333,666666,1000000");
        expect("PASS playback-lifecycle stopped=1 restarted=1 fresh_paints=4");
    } else {
        expect("PASS: same-window geometry and owned handle teardown");
    }
    require(receipt.empty(), "Unexpected trailing Wry receipt evidence.");
}

bool wait_for_drain(const ConfinedProcess& child, bool wry) {
    const auto deadline = Clock::now() + (wry ? 8s : 4s);
    while (child.active_processes() != 0 && Clock::now() < deadline) {
        std::this_thread::sleep_for(wry ? 200ms : 100ms);
    }
    return child.active_processes() == 0;
}

std::string run_child(const Fixture& fixture, const fs::path& image, const fs::path& scratch,
                      Handle verified_image, const std::string& runtime) {
    const auto budget = fixture.wry ? 60s : 20s;
    ConfinedProcess child;
    const auto start = Clock::now();
    {
        const ScopedEnvironment parent(L"RUNNER_TEMP", scratch.parent_path());
        const ScopedEnvironment root(fixture.root_key, scratch);
        const auto profile = fixture.wry ? std::make_unique<ScopedEnvironment>(
            L"WEBVIEW2_USER_DATA_FOLDER", scratch / L"profile") : nullptr;
        child.start(image, scratch);
    }
    verified_image.reset();
    try {
        const auto remaining = std::chrono::duration_cast<std::chrono::milliseconds>(start + budget - Clock::now());
        const bool exited = child.wait(static_cast<DWORD>(remaining.count() > 0 ? remaining.count() : 0));
        const auto elapsed = std::chrono::duration_cast<std::chrono::milliseconds>(Clock::now() - start);
        if (fixture.wry) std::cout << "Fixture child elapsed_ms=" << elapsed.count() << '\n';
        require(exited && elapsed <= budget, "Fixture exceeded its child watchdog.");
        const auto status = child.exit_code();
        require(status != 77, "UNAVAILABLE: synchronous inbox codec prerequisites.");
        if (status != 0) throw std::runtime_error("Fixture exited with status " + std::to_string(status) + ".");
        require(wait_for_drain(child, fixture.wry), "Owned fixture Job did not exit naturally.");
        if (&fixture != &geometry) {
            require(read_evidence(scratch, true, 1024) == fixture.phases, "Incomplete ordered pane phase receipt.");
        }
        if (!fixture.wry) {
            const auto entry = fs::directory_iterator(scratch);
            require(entry != fs::directory_iterator{} && entry->path().filename() == L"phase" &&
                    std::next(entry) == fs::directory_iterator{}, "Unexpected native pane scratch output.");
            return "PASS native-only pane painted=4 first_frame_gdi_acks=2 first_frame_unique=1 "
                   "ordered_pts=0,333333,666666,1000000 windows_closed=2 job_drained=true\n";
        }
        require(plain_directory(GetFileAttributesW((scratch / L"profile").c_str())),
                "No disposable WebView2 profile observed.");
        const auto receipt = read_evidence(scratch, false, 1024);
        validate_wry_receipt(fixture, receipt, runtime, elapsed);
        if (&fixture == &geometry) report_phase(fixture, scratch);
        return receipt;
    } catch (...) {
        try {
            if (!child.wait(0)) child.terminate();
            if (wait_for_drain(child, fixture.wry)) report_phase(fixture, scratch);
            else std::cout << "Diagnostic phase withheld: owned Job did not drain.\n";
        } catch (const std::exception&) {
            std::cout << "Diagnostic phase unavailable: could not verify owned Job drain.\n";
        }
        throw;
    }
}

int run(const Fixture& fixture, const fs::path& image, std::wstring sha, const fs::path& parent) {
    if (!interactive_desktop()) {
        std::cout << "NOT RUN: no accessible current interactive input desktop.\n";
        return 78;
    }
    const auto runtime = fixture.wry ? evergreen_version() : "";
    if (fixture.wry && (runtime.empty() || has_webview_override())) {
        std::cout << "NOT RUN: missing Evergreen WebView2 or existing WebView2 overrides.\n";
        return 78;
    }
    require(image.filename() == fixture.image, "Unexpected fixture executable for this mode.");
    for (auto& digit : sha) {
        if (digit >= L'a' && digit <= L'f') digit = static_cast<wchar_t>(digit - L'a' + L'A');
    }
    auto verified_image = verify_image(image, sha);
    verify_pe(verified_image.get());
    std::cout << "Fixture SHA-256 ";
    for (const auto digit : sha) std::cout << static_cast<char>(digit);
    std::cout << '\n';

    const auto scratch = scratch_directory(parent, fixture);
    std::string proof;
    try {
        proof = run_child(fixture, image, scratch, std::move(verified_image), runtime);
    } catch (...) {
        clean_scratch(scratch, fixture.wry);
        throw;
    }
    clean_scratch(scratch, fixture.wry);
    std::cout << proof << "Owned Job drained; disposable scratch removed.\n";
    return 0;
}
} // namespace

int wmain(int argc, wchar_t** argv) {
    try {
        require(argc == 6 && std::wstring_view(argv[1]) == L"--isolated-vm",
                "Usage: local-proof --isolated-vm <native|clip|geometry> <exe> <SHA-256> <empty-dir>");
        for (const auto* fixture : {&native, &clip, &geometry}) {
            if (argv[2] == fixture->mode) {
                return run(*fixture, fs::absolute(argv[3]), argv[4], fs::absolute(argv[5]));
            }
        }
        require(false, "Expected native, clip or geometry proof mode.");
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
    return 1;
}
