// Inno Setup owns the uninstall log, registration and removal, including
// removal of this launcher. Only run its registered sibling for this role.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <string>
#include <string_view>

namespace {
constexpr wchar_t silent[] = L"/VERYSILENT /SUPPRESSMSGBOXES /NORESTART";

bool regular_file(const std::wstring& path) {
    const DWORD attributes = GetFileAttributesW(path.c_str());
    return attributes != INVALID_FILE_ATTRIBUTES &&
           !(attributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT));
}

bool launch(bool unattended) {
    wchar_t module[32768];
    const DWORD count = GetModuleFileNameW(nullptr, module, ARRAYSIZE(module));
    if (!count || count >= ARRAYSIZE(module)) return false;
    const std::wstring path(module, count);
    const auto slash = path.rfind(L'\\');
    if (slash == std::wstring::npos || path.substr(slash + 1) != L"Stream-IO Uninstaller.exe")
        return false;
    const auto folder = path.substr(0, slash);
    const auto name = folder.substr(folder.rfind(L'\\') + 1);
    std::wstring key = L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\";
    if (name == L"Stream IO Host") key += L"StreamIOHardwareHost_is1";
    else if (name == L"Stream IO Laptop") key += L"StreamIOHardwareLaptop_is1";
    else return false;
    wchar_t entry[32768];
    DWORD size = sizeof(entry);
    if (RegGetValueW(HKEY_CURRENT_USER, key.c_str(), L"UninstallString", RRF_RT_REG_SZ,
                     nullptr, entry, &size) != ERROR_SUCCESS || size < sizeof(wchar_t) ||
        size % sizeof(wchar_t) != 0) return false;

    // Never pass a registry command line to Windows. Extract only the
    // three decimal digits of the log number after checking the whole value.
    const std::wstring registered(entry, size / sizeof(wchar_t) - 1);
    const std::wstring prefix = L"\"" + folder + L"\\unins";
    constexpr std::wstring_view suffix = L".exe\"";
    if (registered.size() != prefix.size() + 3 + suffix.size() ||
        registered.compare(0, prefix.size(), prefix) ||
        registered.substr(prefix.size() + 3) != suffix) return false;
    const auto number = registered.substr(prefix.size(), 3);
    if (number.find_first_not_of(L"0123456789") != std::wstring::npos) return false;
    const auto base = folder + L"\\unins" + number;
    const auto target = base + L".exe";
    if (!regular_file(target) || !regular_file(base + L".dat")) return false;

    std::wstring command = L"\"" + target + L"\"";
    if (unattended) command.append(L" ").append(silent);
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    PROCESS_INFORMATION process{};
    if (!CreateProcessW(target.c_str(), command.data(), nullptr, nullptr, FALSE, 0,
                        nullptr, folder.c_str(), &startup, &process)) return false;
    // Return immediately so Inno Setup can delete the running image.
    CloseHandle(process.hThread);
    CloseHandle(process.hProcess);
    return true;
}
}

int WINAPI wWinMain(HINSTANCE, HINSTANCE, PWSTR args, int) {
    const std::wstring_view arguments(args);
    const bool unattended = arguments == silent;
    if (!arguments.empty() && !unattended) return 2;
    if (launch(unattended)) return 0;
    if (!unattended) {
        MessageBoxW(nullptr, L"Could not start removal. Open Windows Settings > Apps "
                    L"and check the installed Stream IO role.",
                    L"Stream-IO Uninstaller", MB_OK | MB_ICONERROR);
    }
    return 1;
}
