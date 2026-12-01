# Windows feasibility preflight

The Project Owner runs the inventory on the intended RTX 4080 host and intended laptop. Use one approved Windows workstation to build the probe and pass the same binary to both targets if they are x64. This preflight collects inventory and permissions. The [video experiment](001-windows-video-feasibility.md) defines the later capture, codec, presentation and trace checks.

The target RTX 4080, Ryzen 9 7900X and 64 GB RAM are supplied in the [playable LAN spec](../spec/001-playable-lan.md). The earlier WSL-side probe reached a Windows instance reporting build `10.0.26300.9974`, Intel Arc B390 driver `32.0.101.8622` and an interactive-user flag. Its queried surfaces exposed no native MSVC compiler or SDK includes, no Windows Rust/Cargo on PATH and no .NET SDK. The instance's role, the intended laptop's identity and architecture, and native builder availability remain unverified. The owner confirmed availability to operate both intended machines. [Prior observations](001-windows-video-feasibility.md#target-inventory-and-access)

## P1 · Owner inventory

On each target, from the physical console with the desktop unlocked, open Windows PowerShell normally. Paste this block. It queries local inventory, file presence and the current token. For the prompt, supply the drive letter with a colon for the proposed restricted evidence location. Blank uses the system volume. Read the result locally before sharing the allowlisted values below. Report an inaccessible query as unknown. [PowerShell computer inventory](https://learn.microsoft.com/en-us/powershell/scripting/samples/collecting-information-about-computers) · [CPU architecture codes](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-processor) · [GPUView installation layout](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/installing-gpuview)

```powershell
$os = Get-CimInstance Win32_OperatingSystem
$nt = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$computer = Get-CimInstance Win32_ComputerSystem
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)

[pscustomobject]@{
    Windows = $os.Caption
    Edition = $nt.EditionID
    DisplayVersion = $nt.DisplayVersion
    FullBuild = if ($null -ne $nt.UBR) { "$($os.Version).$($nt.UBR)" } else { 'unknown' }
    OsArchitecture = $os.OSArchitecture
    ShellArchitecture = $env:PROCESSOR_ARCHITECTURE
    Model = "$($computer.Manufacturer) $($computer.Model)"
    RamGiB = [math]::Round($computer.TotalPhysicalMemory / 1GB, 1)
    UserInteractive = [Environment]::UserInteractive
    CurrentShellElevated = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
} | Format-List

Get-CimInstance Win32_Processor | Select-Object Name, Architecture | Format-List
Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion | Format-List

$systemDirectory = Join-Path $env:SystemRoot 'System32'
$nativeDirectory = Join-Path $env:SystemRoot 'Sysnative'
if (-not (Test-Path -LiteralPath $nativeDirectory -PathType Container)) {
    $nativeDirectory = $systemDirectory
}
[pscustomobject]@{
    MediaFoundationDll = Test-Path -LiteralPath (Join-Path $nativeDirectory 'mfplat.dll') -PathType Leaf
    Nvenc64Dll = Test-Path -LiteralPath (Join-Path $nativeDirectory 'nvEncodeAPI64.dll') -PathType Leaf
} | Format-List

$programRoots = @($env:ProgramFiles, ${env:ProgramFiles(x86)}) |
    Where-Object { $_ } | Select-Object -Unique
foreach ($root in $programRoots) {
    $wpt = Join-Path $root 'Windows Kits\10\Windows Performance Toolkit'
    $gpuView = Join-Path $wpt 'gpuview\GPUView.exe'
    $traceScript = Join-Path $wpt 'gpuview\Log.cmd'
    $xperf = Join-Path $wpt 'xperf.exe'
    $gpuViewFile = Get-Item -LiteralPath $gpuView -ErrorAction SilentlyContinue
    $xperfFile = Get-Item -LiteralPath $xperf -ErrorAction SilentlyContinue
    [pscustomobject]@{
        WptLocation = 'default Program Files location'
        GpuViewVersion = if ($gpuViewFile) { $gpuViewFile.VersionInfo.FileVersion } else { 'not found' }
        LogCmdPresent = Test-Path -LiteralPath $traceScript -PathType Leaf
        XperfVersion = if ($xperfFile) { $xperfFile.VersionInfo.FileVersion } else { 'not found' }
    } | Format-List
}

$evidenceDrive = Read-Host 'Restricted evidence volume (drive letter and colon, or blank for system volume)'
if (-not $evidenceDrive) { $evidenceDrive = $env:SystemDrive }
$fixedDisks = Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3'
$systemDisk = $fixedDisks | Where-Object DeviceID -eq $env:SystemDrive
$evidenceDisk = $fixedDisks | Where-Object DeviceID -eq $evidenceDrive
[pscustomobject]@{
    SystemFreeGiB = if ($null -ne $systemDisk.FreeSpace) { [math]::Round($systemDisk.FreeSpace / 1GB, 1) } else { 'unknown' }
    EvidenceFreeGiB = if ($null -ne $evidenceDisk.FreeSpace) { [math]::Round($evidenceDisk.FreeSpace / 1GB, 1) } else { 'unknown' }
} | Format-List
```

Complete these observations while leaving current settings in place.

| On the device | Return under `host` or `laptop` |
| --- | --- |
| Read Settings → System → Display. Use **Identify** to distinguish outputs locally. In **Advanced display**, select the intended output and inspect its mode and connected GPU. Read HDR and power settings where shown. Record the actual Windows settings even if they differ from the planned 1920 × 1080 SDR and nominal fixed 60 Hz. | Generic output label, internal panel or external connection, connected GPU, desktop and active signal resolution, refresh rate, SDR/HDR, scale, rotation, variable refresh if shown, AC/battery and power mode. Give the reported clean-output designation for the host and visible panel designation for the laptop. Runtime adapter LUID, hybrid GPU routing and actual codec choice need the probe or later experiment. [Advanced display](https://support.microsoft.com/en-au/windows/hardware/display-graphics/change-the-refresh-rate-on-your-monitor-in-windows) |
| Confirm the machine is an intended target and the owner can operate an unlocked local console on it, run an approved local binary with the ordinary user token and dedicate an output to generated content. Treat `UserInteractive` as a hint and confirm the physical console manually. On Windows N, inspect installed optional features for Media Feature Pack. On the host, read the NVIDIA driver release from NVIDIA Control Panel → Help → System Information if available. | Confirmations as yes, no or unknown, Media Feature Pack status on N editions, GPU/driver inventory and NVIDIA release. DLL presence is inventory evidence. Media Foundation and NVENC startup/capabilities require native calls. Architecture code `9` is x64 and `12` is ARM64. Compare the CPU code with the shell's architecture. [Windows N Media Feature Pack](https://support.microsoft.com/en-au/windows/experience/platform-variants/media-feature-pack-for-windows-n) · [NVIDIA driver release](https://www.nvidia.com/content/Control-Panel-Help/vLatest/en-gb/mergedProjects/nvcplENG/Get_information_about_your_program_and_computer.htm) |
| Confirm the eventual WPT installation or identify a custom local installation if the default checks miss it. Read Properties → Details on `GPUView.exe` and `xperf.exe` and verify `Log.cmd` is present by inspecting the folder. For a later trace, confirm the prospective operator can obtain approved elevation and check free space on the tool/work directory volume if separate. The WPT commands can create multiple ETLs as well as a merged file. Confirm available space against a bounded trace budget before the run. | WPT version if known, GPUView/xperf file versions, `Log.cmd` presence, current shell elevation, ability to obtain future elevation subject to authorization, and free space in GiB for system, evidence and trace work volumes. An ordinary shell with elevation false is expected. [GPUView trace procedure](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/using-gpuview) · [ADK compatibility and servicing](https://learn.microsoft.com/en-us/windows-hardware/get-started/adk-install/) |
| Identify a restricted local staging location on each machine and an existing owner-approved offline transfer method, such as approved removable media. Verify that working folders are outside cloud sync. Agree who can access evidence and when it expires before any capture or trace. | Storage available yes/no/unknown, evidence access approved/pending, and generic transfer method and approval status. Later compare SHA-256 values from the trusted producer manifest after copying. [PowerShell file hashing](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/get-filehash) |

Share the displayed build, edition, architecture, public hardware model, RAM, GPU/driver, version and free-space values plus the summaries above. Use aliases for devices and outputs. Keep device/account names, tags and serial numbers, display identifiers, IP/MAC addresses, local paths and screenshots local. Inventory needs no capture, trace, installer, elevation or display configuration changes.

## P2 · Builder and reproducible artifact

Use an approved x64 Windows workstation with **Visual Studio 2022 Build Tools 17.14 Current Channel**, MSVC **v143 14.44 x64-hosted/x64-targeted**, and the Windows SDK **10.0.26100** family. Select the Desktop development with C++ workload (`Microsoft.VisualStudio.Workload.VCTools`), its x64/x86 toolset component (`Microsoft.VisualStudio.Component.VC.Tools.x86.x64`) and `Microsoft.VisualStudio.Component.Windows11SDK.26100`. Select supported servicing releases available to the builder and pin the exact versions before the build. The bin-only target machines use Windows-provided APIs. The proposed smoke links the release CRT statically with `/MT`, with Microsoft terms and dependency verification as part of packaging. It requires no Rust, .NET SDK, NVIDIA SDK or WPT on the builder. [VS servicing](https://learn.microsoft.com/en-us/visualstudio/releases/2022/servicing-vs2022) · [MSVC lifecycle](https://learn.microsoft.com/en-us/lifecycle/faq/visual-c-faq) · [Build Tools components](https://learn.microsoft.com/en-us/visualstudio/install/workload-component-id-vs-build-tools?view=visualstudio) · [CRT linkage](https://learn.microsoft.com/en-us/cpp/build/reference/md-mt-ld-use-run-time-library?view=msvc-170)

On the proposed builder, use Windows PowerShell for this read-only check. The output shows compiler candidates from complete Visual Studio 2022 installations that report the x64/x86 C++ toolset component. It also checks the registered Kits root in either registry view. A missing result calls for checking an existing custom installation or selecting another builder. [Microsoft compiler discovery with vswhere](https://github.com/microsoft/vswhere/wiki/Find-VC)

```powershell
$installer = ${env:ProgramFiles(x86)}
if (-not $installer) { $installer = $env:ProgramFiles }
$vswhere = Join-Path $installer 'Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path -LiteralPath $vswhere -PathType Leaf) {
    $instanceJson = & $vswhere -products '*' -version '[17.14,17.15)' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -format json
    $instances = ($instanceJson -join "`n") | ConvertFrom-Json
    foreach ($instance in $instances) {
        $tools = Join-Path $instance.installationPath 'VC\Tools\MSVC'
        foreach ($version in Get-ChildItem -LiteralPath $tools -Directory -ErrorAction SilentlyContinue) {
            $compilerPath = Join-Path $version.FullName 'bin\Hostx64\x64\cl.exe'
            $compiler = Get-Item -LiteralPath $compilerPath -ErrorAction SilentlyContinue
            [pscustomobject]@{
                ProductId = $instance.productId
                InstallationVersion = $instance.installationVersion
                ToolsetDirectory = $version.Name
                ClX64FileVersion = if ($compiler) { $compiler.VersionInfo.FileVersion } else { 'not found' }
            } | Format-List
        }
    }
} else {
    'Visual Studio Installer inventory tool not found at its default location'
}

$kitKeys = @(
    'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots',
    'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots'
)
$kitRoots = Get-ItemProperty -LiteralPath $kitKeys -Name KitsRoot10 -ErrorAction SilentlyContinue |
    Select-Object -ExpandProperty KitsRoot10 -Unique
foreach ($root in $kitRoots) {
    Get-ChildItem -LiteralPath (Join-Path $root 'Include') -Directory -ErrorAction SilentlyContinue |
        ForEach-Object {
            $lib = Join-Path $root "Lib\$($_.Name)\um\x64"
            [pscustomobject]@{
                SdkDirectory = $_.Name
                DxgiAndD3D11Headers = (Test-Path -LiteralPath (Join-Path $_.FullName 'shared\dxgi.h') -PathType Leaf) -and
                    (Test-Path -LiteralPath (Join-Path $_.FullName 'um\d3d11.h') -PathType Leaf)
                MediaFoundationHeader = Test-Path -LiteralPath (Join-Path $_.FullName 'um\mfapi.h') -PathType Leaf
                X64ImportLibs = (Test-Path -LiteralPath (Join-Path $lib 'dxgi.lib') -PathType Leaf) -and
                    (Test-Path -LiteralPath (Join-Path $lib 'd3d11.lib') -PathType Leaf) -and
                    (Test-Path -LiteralPath (Join-Path $lib 'mfplat.lib') -PathType Leaf) -and
                    (Test-Path -LiteralPath (Join-Path $lib 'ole32.lib') -PathType Leaf)
            } | Format-List
        }
}
```

For the authorized build, record the Build Tools servicing version and installer provenance, exact compiler and linker versions from the selected tools, and full Windows SDK **package** version and source/hash alongside its include/lib directory version. The `10.0.26100.0` directory family does not identify the SDK servicing package. Use the fixed-release Microsoft bootstrapper or approved offline layout for a reproducible installation. Invoke the selected installation's `VC\Auxiliary\Build\vcvarsall.bat` with `x64 10.0.26100.0 -vcvars_ver=<exact toolset directory>` in a fresh Command Prompt. Check the return code, `VCToolsVersion`, `WindowsSDKVersion`, paths and `cl /Bv` output locally. The compiler-only `/Bv` probe may report a missing source argument. Capture the compiler banner during the real build and require a successful build. Archive the precise arguments, upstream versions and hashes in the build manifest. [Release history and fixed bootstrappers](https://learn.microsoft.com/en-us/visualstudio/releases/2022/release-history) · [Developer shell syntax](https://learn.microsoft.com/en-us/cpp/build/building-on-the-command-line?view=msvc-170) · [Windows SDK servicing packages](https://learn.microsoft.com/en-us/windows/apps/windows-sdk/downloads)

For the subsequent encoder build, start with the NVIDIA Video Codec SDK **13.0** API and pin the exact official package revision, package SHA-256 and `Interface/nvEncodeAPI.h` SHA-256 in the manifest. SDK 13.0 lists Windows driver release 570 or later. Confirm the owner's actual release and compare the driver's `NvEncodeAPIGetMaxSupportedVersion` to the required header API at runtime before opening an encoder session. Load the NVIDIA-installed library from the Windows system directory on the host. A missing or incompatible API ends that stage pending review of either an explicitly pinned earlier SDK or an authorized driver change. The Project Owner reviews the exact Visual Studio/SDK use rights, CRT delivery, NVIDIA terms, and applicable codec obligations before approving the relevant use or distribution. Keep the NVIDIA header in the approved local SDK location while terms and vendoring are unresolved. [NVIDIA SDK requirements](https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/read-me/index.html) · [NVENC API guide](https://docs.nvidia.com/video-technologies/video-codec-sdk/13.0/nvenc-video-encoder-api-prog-guide/) · [NVIDIA agreement](https://developer.nvidia.com/nvidia-video-codec-sdk-license-agreement) · [Visual Studio licensing](https://www.microsoft.com/licensing/guidance/Visual-Studio)

If the default builder is unavailable, prefer an existing licensed and approved Visual Studio 2022 installation with the same compiler and SDK. A dedicated approved Windows workstation or local Windows VM with those tools can build the binary. Actual hardware checks still run on the intended consoles. A fresh setup, SDK download, driver or Media Feature Pack change, WPT install and later tracing elevation each require the relevant owner authorization before proceeding with that action. If the laptop is ARM64, qualify a matching native ARM64 variant with the matching MSVC component, SDK libraries and target media APIs. An x64 emulation smoke leaves native ARM64 validation open. If neither an approved builder nor a matching target toolchain is available, retain the native dependency as open and continue bounded portable work. [MSVC architecture selection](https://learn.microsoft.com/en-us/cpp/build/building-on-the-command-line?view=msvc-170) · [Windows on Arm emulation](https://learn.microsoft.com/en-us/windows/arm/apps-on-arm-x86-emulation)

## P3 · First native increment and handoff

The proposed first increment is one console program with a `--probe` entry point. Its purpose is to prove the native compiler, Windows SDK linkage, local launch and basic API initialization. From the prepared compiler shell, the implementation owner should publish a single clean build command. For a single source named `windows_preflight.cpp` and an existing fresh `out` folder, the proposed command shape is:

```bat
cl /nologo /Bv /std:c++20 /EHsc /W4 /WX /O2 /MT windows_preflight.cpp /Foout\windows_preflight.obj /Feout\windows_preflight.exe /link dxgi.lib d3d11.lib mfplat.lib ole32.lib
dumpbin /headers out\windows_preflight.exe
dumpbin /dependents out\windows_preflight.exe
```

Require a successful clean build, the intended PE machine and expected system imports. This build imports Media Foundation on both targets, so confirm `mfplat.dll` before launch. The ordinary-user probe should create a DXGI factory, enumerate hardware adapters and their attached outputs, and create a D3D11 device on the explicitly selected adapter using `D3D_DRIVER_TYPE_UNKNOWN` and video support. Confirm the host output belongs to the RTX. On the laptop, record the panel's adapter separately if it differs from the selected video device. Record the selected device's feature level and require Media Foundation startup and shutdown on the laptop's COM-initialized main thread. Release all resources on success and failure. Require an informative nonzero exit if the requested adapter/output is unavailable or a required API fails. Exercise a deliberately unmatched adapter/output selection and then a second successful start. Scope this stage to enumeration and initialization. Desktop Duplication frame acquisition, encode/decode sessions, tracing, media files and networking belong to later increments. [D3D11 device creation](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-d3d11createdevice) · [Media Foundation initialization](https://learn.microsoft.com/en-us/windows/win32/medfound/initializing-media-foundation)

The implementation owner provides the source revision, exact clean build and role-specific probe commands, compiler/SDK manifest, PE machine, runtime dependencies and binary SHA-256. Before ordinary-user execution, the operator compares `(Get-FileHash -LiteralPath .\windows_preflight.exe -Algorithm SHA256).Hash` with the trusted manifest. A mismatch stops the handoff. Return exit codes and sanitized API results under the approved device aliases. Use local correlation for output identifiers and adapter LUIDs. A fresh reviewer independently checks the exact candidate and repeats the native checks on the two intended consoles. A compiler success or a smoke on a non-target machine leaves target behavior unverified. [File hash semantics](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/get-filehash)

**Mandatory precondition for the later capture run (T004 S1-F1).** The owner must designate a dedicated, clean output and approve local starts on a test-only desktop or equivalent. Confirm that the generated pattern covers the full captured frame throughout warm-up and measurement, including overlays, notifications and pointer handling. Lock, source change, capture loss, loss of full-frame pattern coverage or any uncertainty about unrelated content requires immediate stop and local quarantine of the entire capture, with automatic reacquisition and transfer suppressed. Before transferring or replaying a fixture, verify pattern-only content across the entire saved fixture locally and record the release disposition. Copy only the approved fixture and index through the agreed offline path, and verify both sizes and SHA-256 values against the trusted run manifest. Approve raw ETL storage and access separately, keep raw ETL and quarantined artifacts restricted locally, and share only approved redacted evidence. If clean-output coverage or attribution cannot be established, leave the corresponding run unverified. [Desktop Duplication API](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/desktop-dup-api) · [GPUView event collection](https://learn.microsoft.com/en-us/windows-hardware/drivers/display/using-gpuview)
