// Disposable Windows runner only. Inno spawns helper processes for both
// wizards. Contain each tree before it starts and address only its own UI.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cstdio>
#include <memory>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>

namespace {
using Handle = std::unique_ptr<void, decltype(&CloseHandle)>;

void require(bool ok, const char* message) {
    if (!ok) throw std::runtime_error(message);
}

bool member(HWND window, HANDLE job) {
    DWORD pid = 0;
    GetWindowThreadProcessId(window, &pid);
    Handle process(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid), CloseHandle);
    BOOL belongs = FALSE;
    return process && IsProcessInJob(process.get(), job, &belongs) && belongs;
}

struct Search {
    HANDLE job;
    const wchar_t* title;
    bool welcome;
    HWND result = nullptr;
    bool styled_confirmation = false;
};

BOOL CALLBACK match(HWND window, LPARAM data) {
    auto& search = *reinterpret_cast<Search*>(data);
    if (!IsWindowVisible(window) || !IsWindowEnabled(window) || !member(window, search.job))
        return TRUE;
    wchar_t kind[64]{}, title[128]{};
    GetClassNameW(window, kind, 64);
    GetWindowTextW(window, title, 128);
    if (wcscmp(title, search.title)) return TRUE;
    const bool styled = wcscmp(kind, L"TTaskDialogForm") == 0;
    if (search.welcome ? wcscmp(kind, L"TWizardForm") != 0 :
                         !styled && wcscmp(kind, L"#32770") != 0) return TRUE;
    search.styled_confirmation = styled;
    search.result = window;
    return FALSE;
}

// Log only structural details of visible windows from this test's job.
// Never print captions, which may contain local paths or other user data.
BOOL CALLBACK describe(HWND window, LPARAM data) {
    if (!IsWindowVisible(window) || !member(window, reinterpret_cast<HANDLE>(data))) return TRUE;
    wchar_t kind[64]{};
    GetClassNameW(window, kind, 64);
    GUITHREADINFO info{};
    info.cbSize = sizeof(info);
    GetGUIThreadInfo(GetWindowThreadProcessId(window, nullptr), &info);
    const auto style = GetWindowLongW(window, GWL_STYLE);
    const bool child = (style & WS_CHILD) != 0;
    RECT rect{};
    GetWindowRect(window, &rect);
    std::fprintf(stderr, "%s%ls id=%d enabled=%d tabstop=%d active=%d focused=%d "
                         "rect=(%ld,%ld)-(%ld,%ld)\n",
                 child ? "  " : "", kind, GetDlgCtrlID(window), IsWindowEnabled(window),
                 (style & WS_TABSTOP) != 0, info.hwndActive == window, info.hwndFocus == window,
                 rect.left, rect.top, rect.right, rect.bottom);
    if (!child) {
        wchar_t title[128]{};
        GetWindowTextW(window, title, 128);
        std::fprintf(stderr, "title=%s\n", !wcscmp(title, L"Stream-IO Installer") ? "installer" :
                     !wcscmp(title, L"Stream-IO Uninstaller") ? "uninstaller" : "unexpected");
        EnumChildWindows(window, describe, data);
    }
    return TRUE;
}

// GetWindowText cannot retrieve another process's control captions.
struct Caption {
    HANDLE job;
    const wchar_t* fragment;
    HWND result = nullptr;
};

BOOL CALLBACK contains(HWND child, LPARAM data) {
    auto& caption = *reinterpret_cast<Caption*>(data);
    wchar_t text[1024]{};
    DWORD_PTR count = 0;
    if (IsWindowVisible(child) && member(child, caption.job) &&
        SendMessageTimeoutW(child, WM_GETTEXT, 1024, reinterpret_cast<LPARAM>(text),
                            SMTO_ABORTIFHUNG | SMTO_BLOCK, 500, &count) &&
        wcsstr(text, caption.fragment)) {
        caption.result = child;
        return FALSE;
    }
    return TRUE;
}

HWND control(HANDLE job, HWND parent, const wchar_t* fragment) {
    Caption caption{job, fragment};
    EnumChildWindows(parent, contains, reinterpret_cast<LPARAM>(&caption));
    return caption.result;
}

bool running(HANDLE job) {
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION info{};
    require(QueryInformationJobObject(job, JobObjectBasicAccountingInformation,
                                      &info, sizeof(info), nullptr) != 0, "job query failed");
    return info.ActiveProcesses != 0;
}

// Inno's styled task dialog nests TNewButton controls in a stack panel.
// Their control IDs are generated at runtime. Enumerate all descendants.
struct Buttons {
    HANDLE job;
    HWND left = nullptr;
    HWND right = nullptr;
    bool extra = false;
};

BOOL CALLBACK collect_button(HWND child, LPARAM data) {
    auto& buttons = *reinterpret_cast<Buttons*>(data);
    wchar_t kind[64]{};
    if (!IsWindowVisible(child) || !member(child, buttons.job) ||
        !GetClassNameW(child, kind, 64) || wcscmp(kind, L"TNewButton")) return TRUE;
    if (!buttons.left) buttons.left = child;
    else if (!buttons.right) buttons.right = child;
    else buttons.extra = true;
    return TRUE;
}

// Inno's English template places Next before Cancel and Yes before No.
Buttons inno_buttons(HANDLE job, HWND window, bool welcome) {
    Buttons buttons{job};
    EnumChildWindows(window, collect_button, reinterpret_cast<LPARAM>(&buttons));
    require(buttons.left && buttons.right && !buttons.extra, "expected two visible Inno buttons");
    RECT first{}, second{};
    require(GetWindowRect(buttons.left, &first) && GetWindowRect(buttons.right, &second),
            "missing button bounds");
    require(first.right <= second.left || second.right <= first.left, "overlapping buttons");
    if (first.left > second.left) std::swap(buttons.left, buttons.right);
    for (HWND button : {buttons.left, buttons.right}) {
        wchar_t text[128]{};
        DWORD_PTR count = 0;
        require(SendMessageTimeoutW(button, WM_GETTEXT, 128, reinterpret_cast<LPARAM>(text),
                                    SMTO_ABORTIFHUNG | SMTO_BLOCK, 500, &count) != 0,
                "Inno button did not respond");
        std::wstring label;
        for (const wchar_t* c = text; *c; ++c)
            if (*c != L'&') label += *c;  // Ignore accelerator markers.
        if (welcome) {
            require(label.find(button == buttons.left ? L"Next" : L"Cancel") != std::wstring::npos,
                    "unexpected welcome button label");
        } else {
            require(label == (button == buttons.left ? L"Yes" : L"No"),
                    "unexpected confirmation button label");
        }
    }
    return buttons;
}

void check_navigation(HWND window, HWND next, HWND cancel, bool inno) {
    const UINT dpi = GetDpiForWindow(window);
    RECT bounds{};
    require(dpi && GetWindowRect(window, &bounds), "missing wizard dimensions");
    require(next && cancel && next != cancel, "missing keyboard control");
    for (HWND button : {next, cancel}) {
        RECT rect{};
        require(IsWindowEnabled(button) && IsWindowVisible(button), "inactive keyboard control");
        require(GetWindowRect(button, &rect) && rect.right > rect.left && rect.bottom > rect.top &&
                rect.left >= bounds.left && rect.top >= bounds.top &&
                rect.right <= bounds.right && rect.bottom <= bounds.bottom, "clipped keyboard control");
        // Native Yes/No buttons may share a tab stop. In that case also
        // require keyboard group navigation to the other choice.
        if (!(GetWindowLongW(button, GWL_STYLE) & WS_TABSTOP)) {
            HWND other = button == next ? cancel : next;
            require(!inno && (GetWindowLongW(other, GWL_STYLE) & WS_TABSTOP) &&
                    GetNextDlgGroupItem(window, other, FALSE) == button,
                    "button unreachable from the keyboard");
        }
    }
    GUITHREADINFO info{};
    info.cbSize = sizeof(info);
    require(GetGUIThreadInfo(GetWindowThreadProcessId(window, nullptr), &info) != 0,
            "cannot inspect keyboard focus");
    // A noninteractive desktop can have no active window. Never activate it.
    if (info.hwndActive == window)
        require(info.hwndFocus == next, "unexpected initial keyboard focus");
    std::printf("DPI %u, tab stops and geometry OK, focus %s\n", dpi,
                info.hwndActive == window ? "verified" : "unavailable on inactive window");
}

void exercise(HANDLE job, bool setup, const std::wstring& role) {
    const wchar_t* title = setup ? L"Stream-IO Installer" : L"Stream-IO Uninstaller";
    bool welcome = setup;
    bool answered = false;
    const auto deadline = GetTickCount64() + 45000;
    while (running(job) && GetTickCount64() < deadline) {
        Sleep(100);
        if (answered) continue;
        Search search{job, title, welcome};
        EnumWindows(match, reinterpret_cast<LPARAM>(&search));
        HWND window = search.result;
        if (!window) continue;
        if (welcome) {
            if (!control(job, window, (L"Install Stream I/O " + role).c_str())) continue;
            const auto buttons = inno_buttons(job, window, true);
            check_navigation(window, buttons.left, buttons.right, true);
            require(member(window, job) && PostMessageW(window, WM_CLOSE, 0, 0),
                    "cannot request setup cancellation");
            welcome = false;
            std::puts("Checked branded welcome, requested cancellation");
        } else {
            const auto prompt = setup ? L"Cancel the " + role + L" installation?" :
                                        L"Remove Stream IO " + role;
            require(control(job, window, prompt.c_str()) != nullptr, "missing role-specific confirmation");
            std::puts(search.styled_confirmation ? "Checked branded Inno confirmation" :
                                                   "Checked branded native confirmation");
            if (!setup)
                require(control(job, window, L"credentials and approvals will stay") &&
                        control(job, window, L"revoke pairing on both PCs"), "missing retention warning");
            // Both prompts default to No. Click the exact verified button
            // so that Inno routes the command via its immediate parent.
            const auto buttons = search.styled_confirmation ? inno_buttons(job, window, false) :
                                 Buttons{job, GetDlgItem(window, IDYES), GetDlgItem(window, IDNO)};
            check_navigation(window, buttons.right, buttons.left, search.styled_confirmation);
            HWND answer = setup ? buttons.left : buttons.right;
            require(member(window, job) && member(answer, job) && IsChild(window, answer) &&
                    PostMessageW(answer, BM_CLICK, 0, 0), "cannot answer confirmation");
            answered = true;
            std::puts(setup ? "Confirmed cancellation" : "Declined removal");
        }
    }
    require(!running(job), "installer tree timeout");
    require(answered, "installer exited before confirmation");
}

void run(const wchar_t* file, bool setup, const std::wstring& role) {
    HIGHCONTRASTW contrast{};
    contrast.cbSize = sizeof(contrast);
    require(SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(contrast), &contrast, 0) != 0,
            "cannot read high contrast setting");
    std::printf("High contrast %s\n", contrast.dwFlags & HCF_HIGHCONTRASTON ? "on" : "off");

    Handle job(CreateJobObjectW(nullptr, nullptr), CloseHandle);
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits{};
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    require(job && SetInformationJobObject(job.get(), JobObjectExtendedLimitInformation,
                                           &limits, sizeof(limits)), "cannot create UI job");
    std::wstring args = L"\"" + std::wstring(file) + L"\"";
    if (setup) args += L" /SP- /NORESTART";
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    PROCESS_INFORMATION process{};
    require(CreateProcessW(file, args.data(), nullptr, nullptr, FALSE, CREATE_SUSPENDED,
                           nullptr, nullptr, &startup, &process) != 0, "cannot start installer");
    Handle child(process.hProcess, CloseHandle);
    Handle thread(process.hThread, CloseHandle);
    if (!AssignProcessToJobObject(job.get(), child.get())) {
        TerminateProcess(child.get(), 1);
        throw std::runtime_error("cannot isolate installer");
    }
    require(ResumeThread(thread.get()) == 1, "cannot resume installer");
    try {
        exercise(job.get(), setup, role);
    } catch (...) {
        EnumWindows(describe, reinterpret_cast<LPARAM>(job.get()));
        throw;
    }
    DWORD code = 0;
    require(GetExitCodeProcess(child.get(), &code) != 0, "missing installer exit status");
    std::printf("Exit code %lu\n", code);
    require(code == (setup ? 2u : 0u), "unexpected setup or launcher exit code");
}
}

int wmain(int argc, wchar_t** argv) {
    if (argc != 4) return 2;
    const std::wstring_view action(argv[1]);
    if (action != L"cancel" && action != L"decline") return 2;
    try {
        run(argv[3], action == L"cancel", argv[2]);
        return 0;
    } catch (const std::exception& error) {
        std::fprintf(stderr, "%s\n", error.what());
        return 1;
    }
}
