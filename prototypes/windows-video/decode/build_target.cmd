@echo off
setlocal DisableDelayedExpansion
if "%~1"=="" goto usage
if not "%~3"=="" goto usage

if /i not "%VSCMD_ARG_HOST_ARCH%"=="x64" goto toolchain
if /i not "%VSCMD_ARG_TGT_ARCH%"=="x64" goto toolchain
if not "%VCToolsVersion:~0,6%"=="14.44." goto toolchain
if not "%WindowsSDKVersion%"=="10.0.26100.0\" goto toolchain
if not defined VCToolsInstallDir goto toolchain
set "compiler=%VCToolsInstallDir%\bin\Hostx64\x64"
if not exist "%compiler%\cl.exe" goto toolchain
if not exist "%compiler%\dumpbin.exe" goto toolchain

rem Only fixed build flags reach cl. Never pass environment text through.
set "kit="
set "target=video-decode"
if "%~2"=="decode-1440" (
  set "kit=/DSTREAM_IO_DESKTOP_1440=1"
  set "target=video-decode-1440"
)
for %%V in (1440 1600 1800) do if "%~2"=="decode-%%V-120" (
  set "kit=/DSTREAM_IO_DESKTOP_120=%%V"
  set "target=video-decode-%%V-120"
)
if not "%~2"=="" if not defined kit goto usage
if defined STREAM_IO_SYNTHETIC_KIT (
  if defined kit goto usage
  setlocal EnableDelayedExpansion
  if not "!STREAM_IO_SYNTHETIC_KIT!"=="1" (
    >&2 echo Use STREAM_IO_SYNTHETIC_KIT=1 or leave it unset.
    exit /b 2
  )
  endlocal
  set "kit=/DSTREAM_IO_SYNTHETIC_KIT"
)
set "out=%~f1"
if exist "%out%" (
  >&2 echo Use a new decoder build directory.
  exit /b 2
)
mkdir "%out%" || exit /b 1
pushd "%out%" || exit /b 1
set "src=%~dp0.."
set "CL="
set "_CL_="
set "LINK="
set "_LINK_="
echo target=decode MSVC %VCToolsVersion% / Windows SDK %WindowsSDKVersion%
"%compiler%\cl.exe" /nologo /Bv /std:c++17 /utf-8 /EHsc /O2 /MT /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 %kit% /Fe%target%.exe "%src%\decode\main.cpp" "%src%\conversion\synthetic_nv12.cpp" "%src%\pattern\pattern.cpp" "%src%\fixture_index.cpp" /link /MACHINE:X64 d3d11.lib dxgi.lib dxguid.lib mfplat.lib mfuuid.lib wmcodecdspuuid.lib ole32.lib bcrypt.lib user32.lib gdi32.lib
set "build_exit=%ERRORLEVEL%"
echo target=decode compile_exit=%build_exit%
if "%build_exit%"=="0" (
  "%compiler%\dumpbin.exe" /headers "%target%.exe" > headers.txt
  if errorlevel 1 set "build_exit=1"
)
popd
exit /b %build_exit%

:usage
>&2 echo Usage: build_target.cmd ^<new output directory^> [decode-1440^|decode-1440-120^|decode-1600-120^|decode-1800-120]
exit /b 2

:toolchain
>&2 echo Initialize an x64-host x64-target MSVC 14.44 environment with Windows SDK 10.0.26100.0.
exit /b 2
