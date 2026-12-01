# Windows API probe

This ordinary-user CLI checks Windows SDK linkage, DXGI hardware and desktop output enumeration, explicit-adapter D3D11 video device creation, and optional Media Foundation initialization. The Media Foundation step initializes COM in the main thread's multithreaded apartment, starts the platform with `MFSTARTUP_NOSOCKET`, shuts it down, and uninitializes COM on that thread. It creates no media objects. [D3D11 device creation](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-d3d11createdevice) · [Media Foundation startup](https://learn.microsoft.com/en-us/windows/win32/api/mfapi/nf-mfapi-mfstartup)

## Clean x64 build

Use the approved existing VS 2022 Build Tools 17.14 installation, x64-hosted/x64-targeted MSVC v143 14.44 toolset, and Windows SDK 10.0.26100 family. Select the exact versions using the builder inventory in P2 of `docs/research/002-windows-feasibility-preflight.md`. Open a fresh ordinary Command Prompt. Set `PROBE_VS_ROOT` to the selected installation path, `PROBE_VCTOOLS` to the exact MSVC toolset directory name, and `PROBE_SOURCE` to the directory containing the reviewed `windows_preflight.cpp` and this README. Build from the reviewed file bytes in a fresh local staging directory outside cloud sync. Compare both source hashes to the approved candidate manifest before compiling. `out` must be absent at the start.

Run the source hash check from Windows PowerShell in the staging directory.

```powershell
Get-FileHash -LiteralPath 'windows_preflight.cpp','README.md' -Algorithm SHA256 |
    Select-Object @{Name='File'; Expression={Split-Path -Leaf $_.Path}}, Hash
```

Run each line in the same prompt and stop on failure. After `vcvarsall.bat`, confirm that `VCToolsVersion` matches `PROBE_VCTOOLS`, `WindowsSDKVersion` matches `10.0.26100.0\`, and the first `where` results are the selected x64 tools.

```bat
call "%PROBE_VS_ROOT%\VC\Auxiliary\Build\vcvarsall.bat" x64 10.0.26100.0 -vcvars_ver=%PROBE_VCTOOLS%
set VCToolsVersion
set WindowsSDKVersion
where cl.exe
where link.exe
where dumpbin.exe
set CL=
set _CL_=
set LINK=
set _LINK_=
cd /d "%PROBE_SOURCE%"
mkdir out
cl /nologo /Bv /std:c++20 /EHsc /W4 /WX /O2 /MT windows_preflight.cpp /Foout\windows_preflight.obj /Feout\windows_preflight.exe /link /MACHINE:X64 /VERSION:0.1 dxgi.lib d3d11.lib mfplat.lib ole32.lib
dumpbin /headers out\windows_preflight.exe
dumpbin /dependents out\windows_preflight.exe
dumpbin /imports out\windows_preflight.exe
```

Require a zero build exit, `8664` x64 and a console subsystem in the PE headers, and image version major `0`, minor `1`. Inspect the actual DLL and function imports for DXGI (`CreateDXGIFactory1`), D3D11 (`D3D11CreateDevice`), Media Foundation (`MFStartup`, `MFShutdown`), COM (`CoInitializeEx`, `CoUninitialize`), and ordinary Windows system imports. The dynamic Microsoft C/C++ runtime DLLs are unexpected with `/MT`. Media Foundation is a load-time dependency for both roles. Retain the output from all three `dumpbin` commands locally. [PE image version](https://learn.microsoft.com/en-us/cpp/build/reference/version-version-information) · [DUMPBIN options](https://learn.microsoft.com/en-us/cpp/build/reference/dumpbin-options) · [CRT linkage](https://learn.microsoft.com/en-us/cpp/build/reference/md-mt-ld-use-run-time-library)

In Windows PowerShell opened in the same staging directory, record the SHA-256 values by filename. The build record includes the source revision, or the Git base and reviewed candidate manifest hash for an uncommitted candidate, and both source file hashes. Include the exact command, Build Tools servicing version and installer provenance, `cl /Bv` and linker versions, Windows SDK include/lib directory version and exact SDK servicing package version/source/hash, and the PE and import observations. Record the binary by its PE image version and SHA-256 and use that hash as the trusted handoff value. Keep raw tool output with local paths restricted. [File hash semantics](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/get-filehash)

```powershell
(Get-FileHash -LiteralPath 'out\windows_preflight.exe' -Algorithm SHA256).Hash
```

## Target console checks

After candidate review, use the same approved binary on both targets when both are confirmed x64. Keep the executable in a restricted local staging folder. Confirm physical unlocked consoles, the intended target roles, an ordinary user shell, and `mfplat.dll` on both targets using the preflight inventory. A different target architecture needs the corresponding reviewed native build. In Windows PowerShell from the executable directory, run the following and compare the hash to the trusted handoff value. Stop for a mismatch, a missing prerequisite, or a listing failure.

```powershell
(Get-FileHash -LiteralPath '.\windows_preflight.exe' -Algorithm SHA256).Hash
```

```powershell
& .\windows_preflight.exe --probe --list
$LASTEXITCODE # expect 0
```

The listing contains DXGI adapter indices, vendor/device IDs and locally assigned LUIDs. It includes adapters without attached outputs. Output indices are local to the parent adapter and lines represent outputs attached to the desktop. Match the panel or output against the local Windows display inventory using its attached GPU, desktop arrangement and, when available, the GDI display name. GDI names and Settings display numbers use separate numbering. Match vendor/device IDs to the intended GPU, using locally inspected GPU inventory where needed. Keep LUIDs, display names, coordinates and raw listing local. If the mapping is ambiguous, leave it unverified. Rerun the listing after changes to display topology or adapters. [Adapter enumeration](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgifactory1-enumadapters1) · [Output descriptor](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_output_desc)

On the **host**, enter the listed RTX adapter index and an output index listed under it. The probe checks the output on that adapter and creates the device on the same adapter.

```powershell
$adapter = Read-Host 'RTX adapter index'
$output = Read-Host 'Attached output index on that RTX adapter'
$selection = @('--probe', '--adapter', $adapter, '--output', $output)
```

On the **laptop**, select the intended video adapter and the adapter and output indices for the laptop panel. If the panel uses the video adapter, enter the same adapter index for both prompts. The panel selection checks attachment and routing. The device is created on `--adapter`. `--mf` requires COM and Media Foundation startup and teardown.

```powershell
$adapter = Read-Host 'Laptop video adapter index'
$panelAdapter = Read-Host 'Adapter index for the laptop panel'
$output = Read-Host 'Laptop panel output index on the panel adapter'
$selection = @('--probe', '--adapter', $adapter, '--output', $output, '--output-adapter', $panelAdapter, '--mf')
```

On each target, run the first success, two expected failures, then the same success in a fresh process. Run each invocation and its exit check before advancing. Stop at an unexpected exit or API result. The unmatched index is within the accepted unsigned 32-bit range and beyond actual enumerated entries. On success check `d3d11=ok`, `video_interface=ok`, the feature level and the requested indices. The laptop must also report `com=ok mf_startup=ok mf_shutdown=ok`. D3D11 uses the API's default feature-level list and reports the level returned for that request. [Feature-level defaults](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-d3d11createdevice)

```powershell
& .\windows_preflight.exe @selection
$LASTEXITCODE # expect 0
& .\windows_preflight.exe --probe --adapter 4294967295 --output $output
$LASTEXITCODE # expect 3 and error stage=adapter-unavailable
$badOutput = $selection.Clone()
$badOutput[4] = '4294967295'
& .\windows_preflight.exe @badOutput
$LASTEXITCODE # expect 4 and error stage=output-unavailable
& .\windows_preflight.exe @selection
$LASTEXITCODE # expect 0
```

The application returns the codes below after it launches. A nonzero API failure includes the first failing call and its hexadecimal HRESULT on stderr. A loader error is separate from application exit codes.

| Exit | Result |
| --- | --- |
| `0` | Enumeration or all requested checks succeeded |
| `2` | Invalid arguments |
| `3` | Hardware adapter unavailable |
| `4` | Output missing or detached from the selected output adapter |
| `5` | DXGI factory, enumeration or descriptor call failed |
| `6` | D3D11 device creation or `ID3D11VideoDevice` query failed |
| `7` | COM initialization failed |
| `8` | Media Foundation startup failed |
| `9` | Media Foundation shutdown failed |

Return results privately to the coordinator under the approved `host` and `laptop` aliases. Include binary SHA-256, OS/build and driver versions, the confirmed GPU and generic output aliases, whether the panel and video adapter match, the D3D11 feature level, COM/MF results when requested, and each exit code and failing stage/HRESULT. Share only the sanitized summary. Keep raw logs and machine-local identifiers in restricted staging. Record missing observations as unknown.
