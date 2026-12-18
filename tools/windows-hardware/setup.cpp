// One entry point. Keep the existing per-role installer identities for upgrades.
#include <windows.h>
#include <commctrl.h>
#include <filesystem>
#include <string>
#include <string_view>
#include <objbase.h>
#pragma comment(linker, "/manifestdependency:\"type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'\"")

namespace {
namespace fs = std::filesystem;
constexpr int host = 101, laptop = 102;

int choose(HINSTANCE app) {
    const TASKDIALOG_BUTTON choices[] = {
        {host, L"Gaming PC\nShare a display with your paired laptop"},
        {laptop, L"Laptop\nStart tests and view the gaming PC"}};
    TASKDIALOGCONFIG dialog{};
    dialog.cbSize = sizeof(dialog);
    dialog.hInstance = app;
    dialog.pszMainIcon = MAKEINTRESOURCE(1);
    dialog.pszWindowTitle = L"Stream I/O Setup";
    dialog.pszMainInstruction = L"How will you use this PC?";
    dialog.pszContent = L"Run this same installer on the other PC and choose the other role.";
    dialog.dwFlags = TDF_USE_COMMAND_LINKS;
    dialog.dwCommonButtons = TDCBF_CANCEL_BUTTON;
    dialog.cButtons = 2;
    dialog.pButtons = choices;
    int role = 0;
    return SUCCEEDED(TaskDialogIndirect(&dialog, &role, nullptr, nullptr)) ? role : 0;
}

struct Scratch {
    fs::path directory;
    ~Scratch() {
        std::error_code ignored;
        fs::remove(directory / L"setup.exe", ignored);
        fs::remove(directory, ignored);
    }
};

int install(HINSTANCE app, int role, bool silent) {
    const auto resource = FindResourceW(app, MAKEINTRESOURCE(role), RT_RCDATA);
    if (!resource) return 1;
    const auto size = SizeofResource(app, resource);
    const auto bytes = LockResource(LoadResource(app, resource));
    GUID id{};
    wchar_t name[40]{};
    if (!bytes || !size || FAILED(CoCreateGuid(&id)) || !StringFromGUID2(id, name, 40)) return 1;
    const auto dir = fs::temp_directory_path() / name;
    if (!fs::create_directory(dir)) return 1;
    Scratch cleanup{dir};
    const auto path = dir / L"setup.exe";
    const auto file = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return 1;
    DWORD written = 0;
    const auto ok = WriteFile(file, bytes, size, &written, nullptr);
    if (!CloseHandle(file) || !ok || written != size) return 1;
    std::wstring args = L"\"" + path.wstring() + L"\" /SP- /NORESTART";
    if (silent) args += L" /VERYSILENT /SUPPRESSMSGBOXES";
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    PROCESS_INFORMATION process{};
    if (!CreateProcessW(path.c_str(), args.data(), nullptr, nullptr, FALSE, 0, nullptr, dir.c_str(),
                        &startup, &process)) return 1;
    CloseHandle(process.hThread);
    DWORD code = 1;
    if (WaitForSingleObject(process.hProcess, INFINITE) == WAIT_OBJECT_0)
        GetExitCodeProcess(process.hProcess, &code);
    CloseHandle(process.hProcess);
    return static_cast<int>(code);
}
}

int WINAPI wWinMain(HINSTANCE app, HINSTANCE, PWSTR command, int) {
    const std::wstring_view args(command);
    // Only fixed switches for disposable-runner smoke tests. Never forward arbitrary arguments.
    const auto role = args.empty() ? choose(app) : args == L"/silent-host" ? host :
                      args == L"/silent-laptop" ? laptop : 0;
    if (role == IDCANCEL) return 2;
    int code = 1;
    try {
        if (role == host || role == laptop) code = install(app, role, !args.empty());
    } catch (const fs::filesystem_error&) {
        code = 1;
    }
    if (code == 1 && args.empty())
        MessageBoxW(nullptr, L"Could not start setup. Check your temporary folder and the installer.",
                    L"Stream I/O", MB_ICONERROR);
    return code;
}
