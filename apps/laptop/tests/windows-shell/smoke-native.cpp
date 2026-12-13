#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <bcrypt.h>
#include <oleauto.h>
#include <uiautomation.h>
#include <wtsapi32.h>
#include <wrl/client.h>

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
#include <type_traits>
#include <utility>

namespace {
namespace fs = std::filesystem;
using namespace std::chrono_literals;
using Microsoft::WRL::ComPtr;

void require(bool condition, const char* message) {
    if (!condition) throw std::runtime_error(message);
}

struct CloseHandleDeleter {
    void operator()(void* handle) const { CloseHandle(handle); }
};
using Handle = std::unique_ptr<void, CloseHandleDeleter>;

Handle file_handle(HANDLE handle) {
    return Handle(handle == INVALID_HANDLE_VALUE ? nullptr : handle);
}

std::wstring environment(const wchar_t* name) {
    const auto size = GetEnvironmentVariableW(name, nullptr, 0);
    if (size == 0) return {};
    std::wstring value(size, L'\0');
    const auto length = GetEnvironmentVariableW(name, value.data(), size);
    require(length < size, "Environment changed during hosted smoke.");
    value.resize(length);
    return value;
}

void require_hosted() {
    require(environment(L"GITHUB_ACTIONS") == L"true" &&
            environment(L"RUNNER_ENVIRONMENT") == L"github-hosted" &&
            environment(L"RUNNER_OS") == L"Windows" &&
            environment(L"STREAM_IO_INTERACTIVE_CI") == L"1",
            "The startup smoke is restricted to isolated interactive Windows CI runners.");
}

DWORD session_id() {
    DWORD session = 0;
    require(ProcessIdToSessionId(GetCurrentProcessId(), &session) != FALSE,
            "Could not identify the hosted runner session.");
    return session;
}

bool visible_window_station() {
    USEROBJECTFLAGS flags{};
    return GetUserObjectInformationW(GetProcessWindowStation(), UOI_FLAGS, &flags,
                                     sizeof(flags), nullptr) &&
           (flags.dwFlags & WSF_VISIBLE) != 0;
}

void require_interactive_session() {
    require(session_id() != 0 && visible_window_station(),
            "These tests require an isolated interactive Windows desktop.");
}

std::wstring object_name(HANDLE object) {
    if (!object) return {};
    std::array<wchar_t, 512> name{};
    return GetUserObjectInformationW(object, UOI_NAME, name.data(),
                                    static_cast<DWORD>(sizeof(name)), nullptr)
        ? std::wstring(name.data()) : std::wstring{};
}

bool interactive_desktop() {
    const auto session = session_id();
    if (session == 0) return false;

    wchar_t* state = nullptr;
    DWORD length = 0;
    if (!WTSQuerySessionInformationW(WTS_CURRENT_SERVER_HANDLE, session, WTSConnectState,
                                    &state, &length)) return false;
    const auto active = length == sizeof(WTS_CONNECTSTATE_CLASS) && state &&
                        *reinterpret_cast<WTS_CONNECTSTATE_CLASS*>(state) == WTSActive;
    WTSFreeMemory(state);
    if (!active || object_name(GetProcessWindowStation()) != L"WinSta0" ||
        !visible_window_station()) return false;

    const auto input = OpenInputDesktop(0, FALSE, DESKTOP_READOBJECTS);
    if (!input) return false;
    const std::unique_ptr<std::remove_pointer_t<HDESK>, decltype(&CloseDesktop)>
        owned_input(input, CloseDesktop);
    const auto current = object_name(GetThreadDesktop(GetCurrentThreadId()));
    return current == L"Default" && current == object_name(owned_input.get());
}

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

std::string evergreen_version() {
    constexpr wchar_t machine_key[] =
        L"SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    constexpr wchar_t user_key[] =
        L"Software\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    const std::wregex valid(L"[0-9]+\\.[0-9]+\\.[0-9]+\\.[0-9]+");
    for (const auto& entry : {std::pair{HKEY_LOCAL_MACHINE, machine_key},
                              std::pair{HKEY_CURRENT_USER, user_key}}) {
        std::array<wchar_t, 128> buffer{};
        auto bytes = static_cast<DWORD>(sizeof(buffer));
        if (RegGetValueW(entry.first, entry.second, L"pv", RRF_RT_REG_SZ,
                         nullptr, buffer.data(), &bytes) != ERROR_SUCCESS) continue;
        const std::wstring version(buffer.data());
        if (std::regex_match(version, valid) &&
            version.find_first_of(L"123456789") != std::wstring::npos) {
            std::string ascii;
            for (const auto digit : version) ascii += static_cast<char>(digit);
            return ascii;
        }
    }
    return {};
}

bool webview_override() {
    for (const auto* key : {
        L"WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", L"WEBVIEW2_USER_DATA_FOLDER",
        L"WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", L"WEBVIEW2_RELEASE_CHANNEL_PREFERENCE",
        L"WEBVIEW2_CHANNEL_SEARCH_KIND", L"WEBVIEW2_RELEASE_CHANNELS",
        L"WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER", L"WEBVIEW2_WAIT_FOR_SCRIPT_DEBUGGER",
    }) {
        if (!environment(key).empty()) return true;
    }
    return false;
}

enum class Mode { connection, layout, media, private_preview, status };

Mode read_mode(std::wstring_view value) {
    if (value == L"default") return Mode::connection;
    if (value == L"layout") return Mode::layout;
    if (value == L"media") return Mode::media;
    if (value == L"private-preview") return Mode::private_preview;
    if (value == L"status") return Mode::status;
    throw std::runtime_error("Unexpected hosted probe mode.");
}

fs::path expected_image(const fs::path& runner, Mode mode) {
    const auto target = mode == Mode::status ? L"stream-io-tauri-status"
        : mode == Mode::private_preview ? L"stream-io-tauri-private-ui" : L"stream-io-tauri";
    const auto name = mode == Mode::status ? L"stream-io-status-proof.exe"
        : mode == Mode::media ? L"stream-io-media-probe.exe"
        : mode == Mode::layout ? L"stream-io-layout-probe.exe" : L"stream-io-laptop-shell.exe";
    return runner / target / L"x86_64-pc-windows-msvc" / L"release" / name;
}

struct HashDeleter {
    void operator()(void* hash) const { BCryptDestroyHash(hash); }
};

Handle verify_image(const fs::path& image, std::wstring_view expected) {
    require(expected.size() == 64 &&
            expected.find_first_not_of(L"0123456789ABCDEF") == std::wstring_view::npos,
            "Missing verified hosted PE receipt.");
    // Refuse to follow a replacement at the final path and hold the read
    // handle without write/delete sharing through CreateProcessW.
    auto file = file_handle(CreateFileW(image.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr,
                                        OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, nullptr));
    BY_HANDLE_FILE_INFORMATION info{};
    require(file && GetFileInformationByHandle(file.get(), &info) &&
            (info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) == 0,
            "Refusing to launch a binary outside the verified release build.");
    BCRYPT_HASH_HANDLE raw = nullptr;
    require(BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &raw, nullptr, 0, nullptr, 0, 0) >= 0,
            "Could not initialize SHA-256.");
    const std::unique_ptr<void, HashDeleter> hash(raw);
    std::array<BYTE, 65536> buffer{};
    DWORD count = 0;
    do {
        require(ReadFile(file.get(), buffer.data(), static_cast<DWORD>(buffer.size()), &count,
                         nullptr) != FALSE, "Could not read the verified release build.");
        if (count != 0) {
            require(BCryptHashData(hash.get(), buffer.data(), count, 0) >= 0,
                    "Could not hash the release build.");
        }
    } while (count != 0);
    std::array<BYTE, 32> digest{};
    require(BCryptFinishHash(hash.get(), digest.data(), static_cast<ULONG>(digest.size()), 0) >= 0,
            "Could not finalize the release build hash.");
    std::wstring actual;
    for (const auto byte : digest) {
        constexpr std::wstring_view hex = L"0123456789ABCDEF";
        actual += hex[byte >> 4];
        actual += hex[byte & 15];
    }
    require(actual == expected, "Refusing to launch a binary outside the verified release build.");
    return file;
}

class ConfinedProcess {
public:
    ConfinedProcess() : job_(CreateJobObjectW(nullptr, nullptr)) {
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        require(job_ && SetInformationJobObject(job_.get(), JobObjectExtendedLimitInformation,
                                                &limits, sizeof(limits)),
                "Could not create the hosted kill-on-close Job.");
    }

    void start(const fs::path& image, const fs::path& directory,
               std::wstring_view arguments = {}, DWORD flags = 0) {
        STARTUPINFOW startup{};
        startup.cb = sizeof(startup);
        PROCESS_INFORMATION info{};
        std::wstring command = L"\"" + image.wstring() + L"\"";
        command += arguments;
        require(CreateProcessW(image.c_str(), command.data(), nullptr, nullptr, FALSE,
                               CREATE_SUSPENDED | flags, nullptr,
                               directory.empty() ? nullptr : directory.c_str(), &startup, &info) != FALSE,
                "Could not create the verified process suspended.");
        const Handle thread(info.hThread);
        process_.reset(info.hProcess);
        pid_ = info.dwProcessId;
        if (!AssignProcessToJobObject(job_.get(), process_.get()) ||
            ResumeThread(thread.get()) == static_cast<DWORD>(-1)) {
            TerminateProcess(process_.get(), 1);
            WaitForSingleObject(process_.get(), 3000);
            throw std::runtime_error("Could not start the process inside its owned Job.");
        }
    }

    bool wait(DWORD timeout) const {
        const auto result = WaitForSingleObject(process_.get(), timeout);
        require(result == WAIT_TIMEOUT || result == WAIT_OBJECT_0, "Could not wait for the owned process.");
        return result == WAIT_OBJECT_0;
    }

    DWORD exit_code() const {
        DWORD code = 0;
        require(GetExitCodeProcess(process_.get(), &code) != FALSE, "Could not read the owned exit status.");
        return code;
    }

    void terminate() const {
        require(TerminateProcess(process_.get(), 1) || wait(0),
                "Could not stop the owned accessibility worker.");
    }

    DWORD pid() const { return pid_; }

    DWORD active_processes() const {
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION info{};
        require(QueryInformationJobObject(job_.get(), JobObjectBasicAccountingInformation,
                                          &info, sizeof(info), nullptr) != FALSE,
                "Could not query the owned Job.");
        return info.ActiveProcesses;
    }

private:
    Handle process_;
    Handle job_;
    DWORD pid_ = 0;
};

class TemporaryProfile {
public:
    explicit TemporaryProfile(const fs::path& runner) {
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
        directory_ = runner / (L"stream-io-shell-smoke-" + suffix);
        require(fs::create_directory(directory_), "Could not create a fresh hosted smoke directory.");
    }

    ~TemporaryProfile() { if (!cleanup_attempted_) clean(); }

    bool clean() noexcept {
        cleanup_attempted_ = true;
        for (int attempt = 0; attempt < 10; ++attempt) {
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

class ScopedEnvironment {
public:
    ScopedEnvironment(const wchar_t* key, const fs::path& value)
        : key_(key), previous_(environment(key)) {
        require(SetEnvironmentVariableW(key_, value.c_str()) != FALSE,
                "Could not configure the temporary child profile.");
    }

    ~ScopedEnvironment() {
        SetEnvironmentVariableW(key_, previous_.empty() ? nullptr : previous_.c_str());
    }

private:
    const wchar_t* key_;
    std::wstring previous_;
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
    Shell(Mode mode, const TemporaryProfile& temp, const fs::path& image)
        : mode_(mode), temp_(temp) {
        const ScopedEnvironment webview(L"WEBVIEW2_USER_DATA_FOLDER", temp.profile());
        if (mode == Mode::connection) {
            require(fs::create_directory(temp.pairing()), "Could not create the empty pairing root.");
            const ScopedEnvironment pairing(L"LOCALAPPDATA", temp.pairing());
            child_.start(image, temp.directory());
        } else {
            child_.start(image, temp.directory());
        }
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

    std::string accessibility(std::wstring_view mode) const {
        const auto window = owned_window();
        auto arguments = L" --ax " +
            std::to_wstring(reinterpret_cast<std::uintptr_t>(window)) + L" " +
            std::to_wstring(child_.pid()) + L" ";
        arguments += mode;
        ConfinedProcess worker;
        worker.start(self_image(), {}, arguments, CREATE_NO_WINDOW);
        if (worker.wait(17000)) return std::to_string(worker.exit_code());
        worker.terminate();
        require(worker.wait(3000), "Owned accessibility worker did not stop.");
        return "timeout";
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
        require(fs::is_directory(temp_.profile()), "Temporary WebView2 profile was not observed.");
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
    const TemporaryProfile& temp_;
    ConfinedProcess child_;
    HWND window_ = nullptr;
};

void reply(std::string_view value = "ok") {
    std::cout << value << std::endl;
}

void reply_check(bool value) {
    reply(value ? "yes" : "no");
}

void serve(Shell& shell, std::wstring_view mode) {
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto separator = line.find(' ');
        const std::string_view request(line);
        const auto command = request.substr(0, separator);
        const auto argument = separator == std::string_view::npos ? std::string_view{} : request.substr(separator + 1);
        if (command == "quit") return;
        if (command == "discover") reply_check(shell.discover());
        else if (command == "webview") reply_check(shell.visible_webview());
        else if (command == "ax") reply(shell.accessibility(mode));
        else if (command == "connection") { shell.connection(); reply(); }
        else if (command == "geometry") { shell.geometry(); reply(); }
        else if (command == "play" || command == "stop") { shell.preview(command == "play"); reply(); }
        else if (command == "resize") { shell.resize(); reply(); }
        else if (command == "minimize" || command == "restore") { shell.visibility(command == "minimize"); reply(); }
        else if (command == "title") reply_check(shell.private_title(argument));
        else if (command == "diagnostics") { shell.diagnostics(argument); reply(); }
        else if (command == "marker") reply_check(shell.marker(argument));
        else if (command == "receipt") {
            const auto delimiter = argument.find(' ');
            require(delimiter != std::string_view::npos, "Malformed fixed receipt check.");
            reply_check(shell.receipt(argument.substr(0, delimiter), argument.substr(delimiter + 1)));
        } else if (command == "close") { shell.close(); reply(); }
        else throw std::runtime_error("Unexpected hosted native smoke command.");
    }
}

int smoke(std::wstring_view mode_text, std::wstring_view sha) {
    const auto mode = read_mode(mode_text);
    if (!interactive_desktop()) { reply("skip desktop"); return 0; }
    const auto runtime = evergreen_version();
    if (runtime.empty()) { reply("skip runtime"); return 0; }

    const fs::path runner(environment(L"RUNNER_TEMP"));
    require(runner.is_absolute(), "Missing verified hosted PE receipt.");
    const auto image = expected_image(runner, mode);
    auto verified_image = verify_image(image, sha);
    if (webview_override()) { reply("skip override"); return 0; }

    TemporaryProfile temp(runner);
    try {
        Shell shell(mode, temp, image);
        verified_image.reset();
        reply("ready " + runtime);
        serve(shell, mode_text);
    } catch (...) {
        require(temp.clean(), "Temporary profile cleanup did not complete.");
        throw;
    }
    require(temp.clean(), "Temporary profile cleanup did not complete.");
    reply("stopped");
    return 0;
}
} // namespace

int wmain(int argc, wchar_t** argv) {
    try {
        require_hosted();
        if (argc == 2 && std::wstring_view(argv[1]) == L"--session") {
            require_interactive_session();
            return 0;
        }
        if (argc == 5 && std::wstring_view(argv[1]) == L"--ax") {
            require_interactive_session();
            const auto window = decimal(argv[2]);
            const auto process = decimal(argv[3]);
            require(window <= UINTPTR_MAX && process <= MAXDWORD, "Invalid accessibility worker owner.");
            return accessibility_worker(reinterpret_cast<HWND>(static_cast<std::uintptr_t>(window)),
                                        static_cast<DWORD>(process), read_mode(argv[4]));
        }
        require(argc == 3, "Expected a hosted smoke mode and verified PE hash.");
        require_interactive_session();
        return smoke(argv[1], argv[2]);
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
