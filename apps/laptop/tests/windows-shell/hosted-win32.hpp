#pragma once
#include <windows.h>
#include <bcrypt.h>
#include <wtsapi32.h>

#include <array>
#include <filesystem>
#include <memory>
#include <regex>
#include <stdexcept>
#include <string>
#include <string_view>
#include <type_traits>
#include <utility>

namespace hosted_win32 {
namespace fs = std::filesystem;

inline void require(bool condition, const char* message) {
    if (!condition) throw std::runtime_error(message);
}

struct CloseHandleDeleter {
    void operator()(void* handle) const { CloseHandle(handle); }
};
using Handle = std::unique_ptr<void, CloseHandleDeleter>;

inline Handle file_handle(HANDLE handle) {
    return Handle(handle == INVALID_HANDLE_VALUE ? nullptr : handle);
}

inline std::wstring environment(const wchar_t* name) {
    const auto size = GetEnvironmentVariableW(name, nullptr, 0);
    if (size == 0) return {};
    std::wstring value(size, L'\0');
    const auto length = GetEnvironmentVariableW(name, value.data(), size);
    require(length < size, "Environment changed during hosted smoke.");
    value.resize(length);
    return value;
}

inline void require_hosted() {
    require(environment(L"GITHUB_ACTIONS") == L"true" &&
            environment(L"RUNNER_ENVIRONMENT") == L"github-hosted" &&
            environment(L"RUNNER_OS") == L"Windows" &&
            environment(L"STREAM_IO_INTERACTIVE_CI") == L"1",
            "The startup smoke is restricted to isolated interactive Windows CI runners.");
}

inline DWORD session_id() {
    DWORD session = 0;
    require(ProcessIdToSessionId(GetCurrentProcessId(), &session) != FALSE,
            "Could not identify the hosted runner session.");
    return session;
}

inline bool visible_window_station() {
    USEROBJECTFLAGS flags{};
    return GetUserObjectInformationW(GetProcessWindowStation(), UOI_FLAGS, &flags,
                                     sizeof(flags), nullptr) &&
           (flags.dwFlags & WSF_VISIBLE) != 0;
}

inline void require_interactive_session() {
    require(session_id() != 0 && visible_window_station(),
            "These tests require an isolated interactive Windows desktop.");
}

inline std::wstring object_name(HANDLE object) {
    if (!object) return {};
    std::array<wchar_t, 512> name{};
    return GetUserObjectInformationW(object, UOI_NAME, name.data(),
                                    static_cast<DWORD>(sizeof(name)), nullptr)
        ? std::wstring(name.data()) : std::wstring{};
}

inline bool interactive_desktop() {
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

inline std::string evergreen_version() {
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

struct HashDeleter {
    void operator()(void* hash) const { BCryptDestroyHash(hash); }
};

inline Handle verify_image(const fs::path& image, std::wstring_view expected) {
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

} // namespace hosted_win32
