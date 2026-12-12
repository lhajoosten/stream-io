@echo off
setlocal
if not defined CARGO_TARGET_DIR exit /b 1
if not defined TAURI_CONFIG exit /b 1
call "%~dp0..\..\..\..\.github\scripts\stream-io-msvc.cmd" || exit /b 1
cargo build --frozen --release --target x86_64-pc-windows-msvc --no-default-features --features hosted-status-proof --bin stream-io-status-proof || exit /b 1
git diff --exit-code -- Cargo.lock || exit /b 1
