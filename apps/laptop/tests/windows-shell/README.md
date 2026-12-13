# Local Windows laptop shell proof

Run the five modes from a disposable x64 Windows VM with an unlocked interactive
desktop and the installed Evergreen WebView2 Runtime. Use a disposable user and
an empty directory on the VM's local drive. Keep any paired devices, real
profiles and release artifacts outside this VM. The `--isolated-vm` flag confirms
the operator selected this environment. The runner verifies the input desktop,
rejects WebView2 environment overrides and checks the exact built AMD64 GUI
executable against its recorded SHA-256. It starts the executable suspended,
assigns it to a kill-on-close Windows Job and uses a separate bounded worker for
UI Automation. The shell uses temporary pairing and WebView2 directories.

## Build

Use an x64 Visual Studio 2022 developer prompt with MSVC 14.44 and SDK
10.0.26100.0, Rust 1.100.1 with the `x86_64-pc-windows-msvc` target, and the Node
and npm versions pinned by the laptop app. Start from the checkout root and use
a fresh output directory for each candidate.

```bat
set "checkout=%CD%"
set "proof=%checkout%\.swarm\build\laptop-shell"
mkdir "%proof%\scratch"
cd /d "%proof%"
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MD /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 "%checkout%\apps\laptop\tests\windows-shell\smoke-native.cpp" /link /out:smoke-native.exe user32.lib advapi32.lib bcrypt.lib ole32.lib oleaut32.lib uiautomationcore.lib uuid.lib wtsapi32.lib
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MD /W4 /WX "%checkout%\apps\laptop\tests\windows-shell\smoke-phases-test.cpp"
smoke-phases-test.exe
mkdir "%proof%\media-abi"
cd /d "%proof%\media-abi"
cl /nologo /std:c++17 /utf-8 /EHsc /O2 /MD /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /DSTREAM_IO_TEST_PANE_ABI /c "%checkout%\prototypes\windows-video\inbox-h264\main.cpp" "%checkout%\prototypes\windows-video\pattern\pattern.cpp"
lib /nologo /OUT:verified_clip.lib main.obj pattern.obj

cd /d "%checkout%\apps\laptop"
node --version
npm --version
npm ci --ignore-scripts --no-audit --no-fund
npm run build:native
node tests/windows-shell/build-assets.ts verify-metadata
cd src-tauri
set "TAURI_CONFIG="
cargo fmt --check
cargo fetch --locked --target x86_64-pc-windows-msvc
set "CARGO_TARGET_DIR=%proof%\default"
cargo test --frozen --release --target x86_64-pc-windows-msvc
cargo build --frozen --release --target x86_64-pc-windows-msvc
set "CARGO_TARGET_DIR=%proof%\connection-and-probes"
cargo build --frozen --release --target x86_64-pc-windows-msvc --no-default-features --features native-session --bin stream-io-laptop-shell
cargo build --frozen --release --target x86_64-pc-windows-msvc --no-default-features --features hosted-layout-probe --bin stream-io-layout-probe
cargo rustc --frozen --release --target x86_64-pc-windows-msvc --no-default-features --features hosted-media-probe --bin stream-io-media-probe -- -L "native=%proof%\media-abi" -l static=verified_clip -C link-arg=mfplat.lib -C link-arg=mf.lib -C link-arg=mfuuid.lib
set "CARGO_TARGET_DIR=%proof%\private-preview"
cargo rustc --frozen --release --target x86_64-pc-windows-msvc --no-default-features --features private-fixed-preview --bin stream-io-laptop-shell -- -L "native=%proof%\media-abi" -l static=verified_clip -C link-arg=mfplat.lib -C link-arg=mf.lib -C link-arg=mfuuid.lib
node ..\tests\windows-shell\build-assets.ts build-audit "%proof%\status"
node --test ..\tests\windows-shell\audit.test.ts
git diff --exit-code -- Cargo.lock
```

All build commands must succeed. The fresh `default` release directory should
contain a single top-level executable, `stream-io-laptop-shell.exe`. The
`connection-and-probes` build also compiles that binary with the explicit
release feature set. The one-way status build checks its
Tauri config and the reviewed digest of the generated browser script before
embedding it. The phase and browser tests replace the native desktop and
WebView message boundary respectively.

## Run

Record each binary's SHA-256 at build time with
`certutil -hashfile path\to\binary.exe SHA256`. Supply that recorded digest
and the actual executable path to the native runner. The connection example
uses the scratch directory created above.

```bat
"%proof%\smoke-native.exe" --isolated-vm default "%proof%\default\x86_64-pc-windows-msvc\release\stream-io-laptop-shell.exe" RECORDED_SHA256 "%proof%\scratch"
```

For each mode, use the matching `x86_64-pc-windows-msvc\release` binary beneath
the target directory in the table. The scratch parent must be empty before
each run.

| Mode | Target directory beneath `%proof%` | Binary | Expected evidence |
| --- | --- | --- | --- |
| `default` | `default` | `stream-io-laptop-shell.exe` | Bundled connection instructions, missing local pairing and normal close |
| `layout` | `connection-and-probes` | `stream-io-layout-probe.exe` | Initial, resized, minimized and restored bounds, then fixed menu intents |
| `media` | `connection-and-probes` | `stream-io-media-probe.exe` | Fixed clip lifecycle and fourteen exact phase receipts through active close |
| `private-preview` | `private-preview` | `stream-io-laptop-shell.exe` | Play, stop, restart, four software markers, diagnostic reset and active close |
| `status` | `status` | `stream-io-status-proof.exe` | Owned main WebView receives exactly the finite Ready and Playing statuses |

Record the checkout SHA, toolchain, VM Windows build, command, executable digest,
Evergreen version, exit code and final receipt for every mode. A passing run
exits 0 after normal close, owned Job drain and scratch removal. Exit 78 means
`NOT RUN` due to an unavailable desktop, WebView2 or accessibility prerequisite. Other
nonzero codes indicate a failed proof. Confirm the parent is empty after each
run and preserve the finite diagnostics with the run record.
