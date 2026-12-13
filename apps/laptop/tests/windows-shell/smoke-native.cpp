#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <oleauto.h>
#include <uiautomation.h>
#include <wrl/client.h>

#include <algorithm>
#include <array>
#include <climits>
#include <chrono>
#include <cstdint>
#include <filesystem>
#include <iostream>
#include <memory>
#include <regex>
#include <stdexcept>
#include <string>
#include <string_view>
#include <thread>

#include "hosted-win32.hpp"
#include "smoke-phases.hpp"

namespace {
using namespace hosted_win32;
using namespace shell_smoke;
using namespace std::chrono_literals;
using Microsoft::WRL::ComPtr;

bool owns_window(HWND window, DWORD pid) {
    DWORD owner = 0;
    return window && GetWindowThreadProcessId(window, &owner) != 0 && owner == pid;
}

std::wstring window_title(HWND window) {
    std::array<wchar_t, 256> title{};
    const auto length = GetWindowTextW(window, title.data(), static_cast<int>(title.size()));
    return std::wstring(title.data(), static_cast<size_t>(length));
}

struct WindowSearch {
    DWORD pid;
    HWND match = nullptr;
};

BOOL CALLBACK find_owned_window(HWND window, LPARAM parameter) {
    auto& search = *reinterpret_cast<WindowSearch*>(parameter);
    if (owns_window(window, search.pid) && IsWindowVisible(window) &&
        GetWindow(window, GW_OWNER) == nullptr) {
        search.match = window;
        return FALSE;
    }
    return TRUE;
}

struct EnvironmentStringsDeleter {
    void operator()(wchar_t* value) const { FreeEnvironmentStringsW(value); }
};

bool webview_override() {
    const std::unique_ptr<wchar_t, EnvironmentStringsDeleter> strings(GetEnvironmentStringsW());
    require(static_cast<bool>(strings), "Could not check for existing WebView2 overrides.");
    for (auto entry = strings.get(); *entry; entry += std::char_traits<wchar_t>::length(entry) + 1) {
        if (_wcsnicmp(entry, L"WEBVIEW2_", 9) == 0) return true;
    }
    return false;
}

Mode read_mode(std::wstring_view value) {
    if (value == L"default") return Mode::connection;
    if (value == L"layout") return Mode::layout;
    if (value == L"media") return Mode::media;
    if (value == L"private-preview") return Mode::private_preview;
    if (value == L"status") return Mode::status;
    throw std::runtime_error("Expected default, layout, media, private-preview or status.");
}

const wchar_t* expected_image(Mode mode) {
    return mode == Mode::status ? L"stream-io-status-proof.exe"
        : mode == Mode::media ? L"stream-io-media-probe.exe"
        : mode == Mode::layout ? L"stream-io-layout-probe.exe" : L"stream-io-laptop-shell.exe";
}

bool plain_directory(DWORD attributes) {
    return attributes != INVALID_FILE_ATTRIBUTES && (attributes & FILE_ATTRIBUTE_DIRECTORY) &&
           !(attributes & FILE_ATTRIBUTE_REPARSE_POINT);
}

void read_exact(HANDLE file, void* data, DWORD size) {
    DWORD count = 0;
    require(ReadFile(file, data, size, &count, nullptr) && count == size, "Incomplete PE header.");
}

void verify_pe(HANDLE file) {
    IMAGE_DOS_HEADER dos{};
    LARGE_INTEGER start{};
    require(SetFilePointerEx(file, start, nullptr, FILE_BEGIN) != FALSE, "Could not seek to the DOS header.");
    read_exact(file, &dos, sizeof(dos));
    require(dos.e_magic == IMAGE_DOS_SIGNATURE && dos.e_lfanew >= static_cast<LONG>(sizeof(dos)),
            "Expected an AMD64 PE32+ Windows GUI binary.");
    start.QuadPart = dos.e_lfanew;
    require(SetFilePointerEx(file, start, nullptr, FILE_BEGIN) != FALSE, "Could not seek to the PE header.");
    IMAGE_NT_HEADERS64 pe{};
    read_exact(file, &pe, sizeof(pe));
    require(pe.Signature == IMAGE_NT_SIGNATURE && pe.FileHeader.Machine == IMAGE_FILE_MACHINE_AMD64 &&
            pe.FileHeader.SizeOfOptionalHeader >= sizeof(pe.OptionalHeader) &&
            (pe.FileHeader.Characteristics & IMAGE_FILE_EXECUTABLE_IMAGE) != 0 &&
            (pe.FileHeader.Characteristics & IMAGE_FILE_DLL) == 0 &&
            pe.OptionalHeader.Magic == IMAGE_NT_OPTIONAL_HDR64_MAGIC &&
            pe.OptionalHeader.Subsystem == IMAGE_SUBSYSTEM_WINDOWS_GUI,
            "Expected an AMD64 PE32+ Windows GUI binary.");
}

class TemporaryProfile {
public:
    explicit TemporaryProfile(const fs::path& parent) {
        require(plain_directory(GetFileAttributesW(parent.c_str())) && fs::is_empty(parent),
                "Use an existing empty disposable directory with no reparse point.");
        GUID guid{};
        std::array<wchar_t, 39> text{};
        require(SUCCEEDED(CoCreateGuid(&guid)) &&
                StringFromGUID2(guid, text.data(), static_cast<int>(text.size())) != 0,
                "Could not name the temporary hosted profile.");
        std::wstring suffix;
        for (const auto digit : std::wstring_view(text.data() + 1, 36)) {
            if (digit != L'-') suffix += digit;
        }
        require(suffix.size() == 32, "Unexpected hosted profile identifier length.");
        directory_ = parent / (L"stream-io-shell-smoke-" + suffix);
        require(fs::create_directory(directory_), "Could not create a fresh hosted smoke directory.");
    }

    ~TemporaryProfile() { if (!cleanup_attempted_) clean(); }

    bool clean() noexcept {
        cleanup_attempted_ = true;
        for (int attempt = 0; attempt < 10; ++attempt) {
            const auto attributes = GetFileAttributesW(directory_.c_str());
            if (attributes == INVALID_FILE_ATTRIBUTES && GetLastError() == ERROR_FILE_NOT_FOUND) return true;
            if (!plain_directory(attributes)) return false;
            std::error_code error;
            fs::remove_all(directory_, error);
            if (!error) return true;
            std::this_thread::sleep_for(300ms);
        }
        return false;
    }

    const fs::path& directory() const { return directory_; }
    fs::path profile() const { return directory_ / L"profile"; }
    fs::path pairing() const { return directory_ / L"local-app-data"; }

private:
    fs::path directory_;
    bool cleanup_attempted_ = false;
};

fs::path self_image() {
    std::array<wchar_t, 32768> path{};
    const auto length = GetModuleFileNameW(nullptr, path.data(), static_cast<DWORD>(path.size()));
    require(length != 0 && length < path.size(), "Could not locate the accessibility worker image.");
    return fs::path(std::wstring(path.data(), length));
}

class ComApartment {
public:
    ComApartment() : result_(CoInitializeEx(nullptr, COINIT_MULTITHREADED)) {}
    ~ComApartment() { if (SUCCEEDED(result_)) CoUninitialize(); }
    bool ready() const { return SUCCEEDED(result_); }
private:
    HRESULT result_;
};

ComPtr<IUIAutomationCondition> name_condition(IUIAutomation& automation, const wchar_t* name) {
    VARIANT value{};
    value.vt = VT_BSTR;
    value.bstrVal = SysAllocString(name);
    require(value.bstrVal != nullptr, "Could not allocate the owned UIA query string.");
    ComPtr<IUIAutomationCondition> condition;
    const auto result = automation.CreatePropertyCondition(UIA_NamePropertyId, value, &condition);
    VariantClear(&value);
    require(SUCCEEDED(result), "Could not prepare the owned UIA name condition.");
    return condition;
}

int accessibility_worker(HWND window, DWORD pid, Mode mode) {
    if (!owns_window(window, pid)) return 21;
    const ComApartment apartment;
    if (!apartment.ready()) return 20;
    ComPtr<IUIAutomation> automation;
    if (FAILED(CoCreateInstance(CLSID_CUIAutomation, nullptr, CLSCTX_INPROC_SERVER,
                                IID_PPV_ARGS(&automation)))) return 20;
    ComPtr<IUIAutomationElement> root;
    int process = 0;
    if (FAILED(automation->ElementFromHandle(window, &root)) || !root ||
        FAILED(root->get_CurrentProcessId(&process)) || static_cast<DWORD>(process) != pid) return 21;

    VARIANT document_type{};
    document_type.vt = VT_I4;
    document_type.lVal = UIA_DocumentControlTypeId;
    ComPtr<IUIAutomationCondition> document_condition;
    if (FAILED(automation->CreatePropertyCondition(UIA_ControlTypePropertyId,
                                                   document_type, &document_condition))) return 20;
    const std::array status_names{
        L"Fixed preview status audit", L"Fixed preview audit listener ready",
        L"Received fixed preview ready", L"Received fixed preview playing"
    };
    const std::array connection_names{
        L"Connect to your gaming PC", L"Confirm both devices", L"Stop or try again",
        L"Open First Run on both devices. Enter the code on the laptop, then refresh pairing here."
    };
    const auto& names = mode == Mode::status ? status_names : connection_names;
    const size_t count = mode == Mode::connection || mode == Mode::status ? 4 : 3;
    std::array<ComPtr<IUIAutomationCondition>, 4> names_conditions;
    for (size_t index = 0; index < count; ++index) {
        names_conditions[index] = name_condition(*automation.Get(), names[index]);
    }
    bool has_document = false;
    unsigned mask = 0;
    const auto deadline = std::chrono::steady_clock::now() + 12s;
    while (std::chrono::steady_clock::now() < deadline) {
        if (!owns_window(window, pid)) return 21;
        ComPtr<IUIAutomationElement> document;
        if (SUCCEEDED(root->FindFirst(TreeScope_Descendants, document_condition.Get(), &document)) &&
            document) {
            has_document = true;
            mask = 0;
            for (size_t index = 0; index < count; ++index) {
                ComPtr<IUIAutomationElement> element;
                if (SUCCEEDED(document->FindFirst(TreeScope_Descendants, names_conditions[index].Get(),
                                                  &element)) && element) {
                    mask |= 1U << index;
                }
            }
            if (mask == (1U << count) - 1U) return 0;
        }
        std::this_thread::sleep_for(250ms);
    }
    if (has_document && mode == Mode::status) return 32 + static_cast<int>(mask);
    return has_document ? 22 : 20;
}

unsigned long long decimal(std::wstring_view value) {
    require(!value.empty() && value.find_first_not_of(L"0123456789") == std::wstring_view::npos,
            "Invalid owned accessibility worker input.");
    size_t read = 0;
    const auto result = std::stoull(std::wstring(value), &read);
    require(read == value.size(), "Invalid owned accessibility worker input.");
    return result;
}

std::wstring menu_label(HMENU menu, UINT index) {
    std::array<wchar_t, 96> name{};
    const auto length = GetMenuStringW(menu, index, name.data(), static_cast<int>(name.size()), MF_BYPOSITION);
    require(length > 0 && static_cast<size_t>(length) < name.size() - 1,
            "Missing or truncated fixed menu label.");
    return std::wstring(name.data(), static_cast<size_t>(length));
}

UINT menu_id(HMENU menu, UINT index, std::wstring_view label) {
    const auto id = GetMenuItemID(menu, static_cast<int>(index));
    require(menu_label(menu, index) == label && id != 0 && id <= 0xffff,
            "Unexpected fixed native menu command.");
    return id;
}

HMENU diagnostics_panel(HMENU menu) {
    const auto connection = GetSubMenu(menu, 1);
    const auto panel = GetSubMenu(connection, 0);
    require(GetMenuItemCount(menu) == 2 && menu_label(menu, 0) == L"Fixed offline preview" &&
            menu_label(menu, 1) == L"Connection" && GetMenuItemCount(connection) == 1 &&
            (GetMenuState(menu, 1, MF_BYPOSITION) & (MF_DISABLED | MF_GRAYED)) == 0 &&
            (GetMenuState(connection, 0, MF_BYPOSITION) & (MF_DISABLED | MF_GRAYED)) == 0 &&
            menu_label(connection, 0) == L"Diagnostics" && GetMenuItemCount(panel) == 11,
            "Missing private Connection > Diagnostics menu.");
    return panel;
}

class Shell {
public:
    Shell(Mode mode, std::wstring_view mode_text, const TemporaryProfile& temp, const fs::path& image)
        : mode_(mode), mode_text_(mode_text), temp_(temp) {
        const ScopedEnvironment proof(L"STREAM_IO_SHELL_PROOF_PARENT", temp.directory().parent_path());
        const ScopedEnvironment webview(L"WEBVIEW2_USER_DATA_FOLDER", temp.profile());
        require(fs::create_directory(temp.pairing()), "Could not create the empty pairing root.");
        const ScopedEnvironment pairing(L"LOCALAPPDATA", temp.pairing());
        child_.start(image, temp.directory());
    }

    bool discover() {
        if (window_) return owns_window(window_, child_.pid()) && !child_.wait(0);
        require(!child_.wait(0), "Verified shell exited before an owned window appeared.");
        WindowSearch search{child_.pid()};
        EnumWindows(find_owned_window, reinterpret_cast<LPARAM>(&search));
        window_ = search.match;
        return owns_window(window_, child_.pid());
    }

    bool visible_webview() const {
        const auto window = owned_window("Shell lost its owned window during startup.");
        // Wry creates its container before WebView2 starts. The container's
        // first child is the document used by its focus handler.
        const auto container = FindWindowExW(window, nullptr, L"WRY_WEBVIEW", nullptr);
        if (!owns_window(container, child_.pid())) return false;
        const auto document = FindWindowExW(container, nullptr, nullptr, nullptr);
        return document && IsWindowVisible(document);
    }

    DWORD accessibility() const {
        const auto window = owned_window();
        auto arguments = L" --isolated-vm --ax " +
            std::to_wstring(reinterpret_cast<std::uintptr_t>(window)) + L" " +
            std::to_wstring(child_.pid()) + L" ";
        arguments += mode_text_;
        ConfinedProcess worker;
        worker.start(self_image(), temp_.directory(), arguments, CREATE_NO_WINDOW);
        if (worker.wait(17000)) {
            const auto code = worker.exit_code();
            std::cout << "Scoped accessibility worker exited with status " << code << ".\n";
            return code;
        }
        worker.terminate();
        require(worker.wait(3000), "Owned accessibility worker did not stop.");
        std::cout << "Scoped accessibility worker timed out before the close request.\n";
        return 20;
    }

    void connection() const {
        require(mode_ == Mode::connection, "Unexpected connection verification.");
        require(window_title(owned_window()) == L"Stream I/O — Connection test (no media)",
                "The default shell did not start native connection mode.");
        require(!fs::exists(temp_.pairing() / L"StreamIO"), "Launching the shell created local pairing data.");
    }

    void geometry() const {
        require(mode_ == Mode::layout, "Unexpected geometry command.");
        const auto menu = GetMenu(owned_window());
        const auto group = GetSubMenu(menu, 0);
        require(menu && group && GetMenuItemCount(menu) == 1 && GetMenuItemCount(group) == 2,
                "Unexpected fixed probe menu shape.");
        const auto start = menu_id(group, 0, L"Start preview intent");
        const auto stop = menu_id(group, 1, L"Stop preview intent");
        require(start != stop, "Duplicate menu command IDs.");
        for (const auto id : {start, start, stop, stop, start, stop}) {
            send_command(id, "Owned native menu command timed out.");
        }
    }

    void preview(bool play) const {
        require(mode_ == Mode::media || mode_ == Mode::private_preview, "Unexpected media command.");
        const auto menu = GetMenu(owned_window());
        const auto group = GetSubMenu(menu, 0);
        const auto private_preview = mode_ == Mode::private_preview;
        require(menu && group && GetMenuItemCount(menu) == (private_preview ? 2 : 1) &&
                GetMenuItemCount(group) == 2, "Unexpected fixed media probe menu.");
        if (private_preview) diagnostics_panel(menu);
        const auto start = menu_id(group, 0, L"Play fixed test clip");
        const auto stop = menu_id(group, 1, L"Stop fixed test clip");
        require(start != stop, "Fixed media owner or menu changed.");
        send_command(play ? start : stop, "Owned fixed media menu command timed out.");
    }

    void resize() const {
        require(mode_ == Mode::media, "Unexpected media resize.");
        const auto window = owned_window();
        RECT original{};
        require(GetWindowRect(window, &original) != FALSE, "Could not measure the fixed owned media window.");
        const auto width = static_cast<std::int64_t>(original.right) - original.left + 80;
        const auto height = static_cast<std::int64_t>(original.bottom) - original.top + 60;
        require(width > 0 && width <= INT_MAX && height > 0 && height <= INT_MAX &&
                SetWindowPos(owned_window(), nullptr, 0, 0, static_cast<int>(width), static_cast<int>(height),
                             SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS),
                "Could not request the fixed owned media resize.");
    }

    void visibility(bool minimized) const {
        require(mode_ == Mode::media, "Unexpected media visibility command.");
        require(ShowWindowAsync(owned_window(), minimized ? SW_MINIMIZE : SW_RESTORE) != FALSE,
                "Could not request the fixed owned media visibility transition.");
    }

    bool private_title(std::string_view phase) const {
        require(mode_ == Mode::private_preview, "Unexpected private title check.");
        std::wstring_view expected;
        if (phase == "ready") expected = L"Stream I/O Laptop | Fixed preview ready";
        else if (phase == "playing") expected = L"Stream I/O Laptop | Playing fixed clip (slow motion)";
        else if (phase == "stopped") expected = L"Stream I/O Laptop | Fixed preview stopped";
        else if (phase == "complete") expected = L"Stream I/O Laptop | Fixed preview complete";
        else throw std::runtime_error("Unexpected private preview phase.");
        return window_title(owned_window("Private preview lost its owned window.")) == expected;
    }

    void diagnostics(std::string_view phase) const {
        require(mode_ == Mode::private_preview, "Unexpected private diagnostics check.");
        require(phase == "Idle" || phase == "Stopped" || phase == "Complete" || phase == "Playing",
                "Unexpected private diagnostic phase.");
        const auto panel = diagnostics_panel(GetMenu(owned_window()));
        std::array<std::wstring, 11> rows;
        for (UINT index = 0; index < static_cast<UINT>(rows.size()); ++index) {
            const auto state = GetMenuState(panel, index, MF_BYPOSITION);
            require(state != static_cast<UINT>(-1) && (state & (MF_DISABLED | MF_GRAYED)) != 0 &&
                    GetSubMenu(panel, static_cast<int>(index)) == nullptr,
                    "Expected read-only diagnostic rows.");
            rows[index] = menu_label(panel, index);
        }
        owned_window();
        const auto fields_message = "Unexpected private diagnostic fields during " + std::string(phase) + ".";
        require(rows[0] == L"Source    Synthetic fixed clip (slow motion)" &&
                rows[1] == L"Phase    " + std::wstring(phase.begin(), phase.end()) &&
                rows[2] == L"Health    Unknown (short clip)" &&
                rows[6] == L"Network RTT    Unavailable" &&
                rows[7] == L"TCP retransmissions    Unavailable" &&
                rows[8] == L"Packet loss    Unavailable" &&
                rows[9] == L"Media arrival variation    Unavailable" &&
                rows[10] == L"Capture-to-presentation latency    Unavailable", fields_message.c_str());
        if (phase == "Complete") {
            require(std::regex_match(rows[3], std::wregex(L"Sample age    [0-9]+ ms at completion")) &&
                    rows[4] == L"Unique software markers    4" &&
                    std::regex_match(rows[5], std::wregex(L"Presentation cadence    [0-9]+\\.[0-9]{2} fps over [1-9][0-9]* ms")),
                    "Missing final fixed software marker evidence.");
        } else if (phase == "Playing") {
            require(rows[3] == L"Sample age    < 1 s" &&
                    std::regex_match(rows[4], std::wregex(L"Unique software markers    [1-3]")),
                    "Expected fresh fixed software markers after restart.");
        } else {
            const auto message = "Unexpected retained fixed software markers during " + std::string(phase) + ".";
            require(rows[3] == L"Sample age    Unknown (no marker)" &&
                    rows[4] == L"Unique software markers    Unknown" &&
                    rows[5] == L"Presentation cadence    Unknown (need two markers)", message.c_str());
        }
    }

    bool marker(std::string_view name) const {
        require(!child_.wait(0), "Verified shell exited during an owned startup step.");
        const auto attributes = GetFileAttributesW(marker_path(name).c_str());
        return attributes != INVALID_FILE_ATTRIBUTES && (attributes & FILE_ATTRIBUTE_DIRECTORY) == 0;
    }

    bool receipt(std::string_view name, std::string_view expected) const {
        require(child_.wait(0) && child_.active_processes() == 0, "Owned Job has not drained.");
        require(!expected.empty() && expected.size() <= 256, "Unexpected fixed receipt length.");
        auto file = file_handle(CreateFileW(marker_path(name).c_str(), GENERIC_READ, FILE_SHARE_READ,
                                            nullptr, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, nullptr));
        BY_HANDLE_FILE_INFORMATION info{};
        if (!file || !GetFileInformationByHandle(file.get(), &info) ||
            (info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) != 0 ||
            info.nFileSizeHigh != 0 || info.nFileSizeLow != expected.size()) return false;
        std::array<char, 256> bytes{};
        DWORD read = 0;
        return ReadFile(file.get(), bytes.data(), info.nFileSizeLow, &read, nullptr) &&
               std::string_view(bytes.data(), read) == expected;
    }

    void close() const {
        const auto window = owned_window("Verified shell no longer owns its original window before close.");
        require(IsWindowEnabled(window) && PostMessageW(window, WM_CLOSE, 0, 0),
                "Could not request close of the owned window.");
        require(child_.wait(8000), "Owned shell timed out after the normal close request.");
        const auto code = child_.exit_code();
        if (code != 0) {
            throw std::runtime_error("Owned shell exited with status " + std::to_string(code) + " after close.");
        }
        require(plain_directory(GetFileAttributesW(temp_.profile().c_str())), "Temporary WebView2 profile was not observed.");
        const auto deadline = std::chrono::steady_clock::now() + 8s;
        while (child_.active_processes() != 0 && std::chrono::steady_clock::now() < deadline) {
            std::this_thread::sleep_for(200ms);
        }
        require(child_.active_processes() == 0, "Owned WebView2 processes did not exit normally.");
    }

private:
    HWND owned_window(const char* message = "Verified shell no longer owns its original window.") const {
        require(!child_.wait(0) && child_.active_processes() != 0 && owns_window(window_, child_.pid()), message);
        return window_;
    }

    void send_command(UINT id, const char* failure) const {
        DWORD_PTR result = 0;
        require(SendMessageTimeoutW(owned_window(), WM_COMMAND, id, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK,
                                    750, &result) != 0, failure);
    }

    fs::path marker_path(std::string_view name) const {
        // Only a bare, bounded filename may be read from this Job's workdir.
        require(name.size() <= 64 &&
                (name == "tauri-layout-receipt" || name == "tauri-native-intent-receipt" ||
                 name.substr(0, 6) == "media-") &&
                name.find_first_not_of("abcdefghijklmnopqrstuvwxyz-") == std::string_view::npos,
                "Unexpected hosted marker name.");
        return temp_.directory() / std::string(name);
    }

    Mode mode_;
    std::wstring_view mode_text_;
    const TemporaryProfile& temp_;
    ConfinedProcess child_;
    HWND window_ = nullptr;
};

template<class Check>
void wait_until(Check&& check, std::chrono::milliseconds interval,
                std::chrono::steady_clock::time_point deadline, const char* message) {
    while (std::chrono::steady_clock::now() < deadline) {
        if (check()) return;
        std::this_thread::sleep_until((std::min)(deadline, std::chrono::steady_clock::now() + interval));
    }
    throw std::runtime_error(message);
}

int smoke(std::wstring_view mode_text, const fs::path& image, std::wstring sha, const fs::path& parent) {
    const auto mode = read_mode(mode_text);
    if (!interactive_desktop()) {
        std::cout << "NOT RUN: no accessible current interactive input desktop.\n";
        return 78;
    }
    const auto runtime = evergreen_version();
    if (runtime.empty() || webview_override()) {
        std::cout << "NOT RUN: missing Evergreen WebView2 or existing WebView2 overrides.\n";
        return 78;
    }

    require(image.filename() == expected_image(mode), "Unexpected shell executable for this mode.");
    for (auto& digit : sha) {
        if (digit >= L'a' && digit <= L'f') digit = static_cast<wchar_t>(digit - L'a' + L'A');
    }
    auto verified_image = verify_image(image, sha);
    verify_pe(verified_image.get());
    std::cout << "Shell SHA-256 ";
    for (const auto digit : sha) std::cout << static_cast<char>(digit);
    std::cout << '\n';

    TemporaryProfile temp(parent);
    Result result{};
    try {
        Shell shell(mode, mode_text, temp, image);
        verified_image.reset();
        result = exercise(mode, shell, [](auto&& check, auto interval, auto deadline, const char* message) {
            wait_until(check, interval, deadline, message);
        });
    } catch (...) {
        require(temp.clean(), "Temporary profile cleanup did not complete.");
        throw;
    }
    require(temp.clean(), "Temporary profile cleanup did not complete.");
    std::cout << result.evidence << " (Evergreen " << runtime << ").\n"
              << "Owned Job drained; disposable scratch removed.\n";
    return result.status;
}
} // namespace

int wmain(int argc, wchar_t** argv) {
    try {
        require(argc == 6 && std::wstring_view(argv[1]) == L"--isolated-vm",
                "Usage: smoke-native --isolated-vm <default|layout|media|private-preview|status> <exe> <SHA-256> <empty-dir>");
        if (std::wstring_view(argv[2]) == L"--ax") {
            BOOL confined = FALSE;
            require(IsProcessInJob(GetCurrentProcess(), nullptr, &confined) && confined && interactive_desktop(),
                    "The accessibility worker requires its owned interactive Job.");
            const auto window = decimal(argv[3]);
            const auto process = decimal(argv[4]);
            require(window <= UINTPTR_MAX && process <= MAXDWORD, "Invalid accessibility worker owner.");
            return accessibility_worker(reinterpret_cast<HWND>(static_cast<std::uintptr_t>(window)),
                                        static_cast<DWORD>(process), read_mode(argv[5]));
        }
        return smoke(argv[2], fs::absolute(argv[3]), argv[4], fs::absolute(argv[5]));
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
