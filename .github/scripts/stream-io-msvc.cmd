@echo off
rem This script sets the toolchain environment for the calling batch step.
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" (
    echo Visual Studio Installer's vswhere.exe is required. 1>&2
    exit /b 1
)

set "STREAM_IO_VS="
for /f "usebackq delims=" %%I in (`"%VSWHERE%" -latest -products * -version "[17.0,18.0)" -requires Microsoft.VisualStudio.Component.VC.14.44.17.14.x86.x64 -property installationPath`) do set "STREAM_IO_VS=%%I"
if not defined STREAM_IO_VS (
    echo Visual Studio 2022 with MSVC 14.44 x64 is required. 1>&2
    exit /b 1
)

call "%STREAM_IO_VS%\VC\Auxiliary\Build\vcvarsall.bat" x64 10.0.26100.0 -vcvars_ver=14.44 || exit /b 1
echo MSVC %VCToolsVersion% / Windows SDK %WindowsSDKVersion%
if not "%VCToolsVersion:~0,6%"=="14.44." exit /b 1
if not "%WindowsSDKVersion%"=="10.0.26100.0\" exit /b 1
exit /b 0
