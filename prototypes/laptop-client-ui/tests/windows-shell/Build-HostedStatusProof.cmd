@echo off
setlocal
if not defined CARGO_TARGET_DIR exit /b 1
if not defined TAURI_CONFIG exit /b 1
call "%ProgramFiles%\Microsoft Visual Studio\2022\Enterprise\VC\Auxiliary\Build\vcvarsall.bat" x64 10.0.26100.0 -vcvars_ver=14.44 || exit /b 1
if not "%VCToolsVersion:~0,6%"=="14.44." exit /b 1
if not "%WindowsSDKVersion%"=="10.0.26100.0\" exit /b 1
cargo build --frozen --release --target x86_64-pc-windows-msvc --features hosted-status-proof --bin stream-io-status-proof || exit /b 1
git diff --exit-code -- Cargo.lock || exit /b 1
