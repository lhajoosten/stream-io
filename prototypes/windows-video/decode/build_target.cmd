@echo off
setlocal
if "%~1"=="" goto usage
if not "%~2"=="" goto usage

if /i not "%VSCMD_ARG_HOST_ARCH%"=="x64" goto toolchain
if /i not "%VSCMD_ARG_TGT_ARCH%"=="x64" goto toolchain
if not "%VCToolsVersion:~0,6%"=="14.44." goto toolchain
if not "%WindowsSDKVersion%"=="10.0.26100.0\" goto toolchain
if not defined VCToolsInstallDir goto toolchain
set "compiler=%VCToolsInstallDir%\bin\Hostx64\x64"
if not exist "%compiler%\cl.exe" goto toolchain
if not exist "%compiler%\dumpbin.exe" goto toolchain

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
"%compiler%\cl.exe" /nologo /Bv /std:c++17 /utf-8 /EHsc /O2 /MT /W4 /WX /DUNICODE /D_UNICODE /D_WIN32_WINNT=0x0A00 /Fevideo-decode.exe "%src%\decode\main.cpp" "%src%\conversion\synthetic_nv12.cpp" "%src%\pattern\pattern.cpp" "%src%\fixture_index.cpp" /link /MACHINE:X64 d3d11.lib dxgi.lib dxguid.lib mfplat.lib mfuuid.lib wmcodecdspuuid.lib ole32.lib bcrypt.lib user32.lib gdi32.lib
set "build_exit=%ERRORLEVEL%"
echo target=decode compile_exit=%build_exit%
if "%build_exit%"=="0" (
  "%compiler%\dumpbin.exe" /headers "video-decode.exe" > headers.txt
  if errorlevel 1 set "build_exit=1"
)
popd
exit /b %build_exit%

:usage
>&2 echo Usage: build_target.cmd ^<new output directory^>
exit /b 2

:toolchain
>&2 echo Initialize an x64-host x64-target MSVC 14.44 environment with Windows SDK 10.0.26100.0.
exit /b 2
