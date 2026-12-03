param([Parameter(Mandatory)][string]$ExpectedSha)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows') {
    throw 'The geometry fixture is restricted to disposable GitHub-hosted Windows runners.'
}
Add-Type -Path (Join-Path $PSScriptRoot '../laptop-client-ui/tests/windows-shell/DesktopSmokeNative.cs')

function Report([string] $line) {
    Write-Output $line
    if ($env:GITHUB_STEP_SUMMARY) { Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Value $line }
}
if (![DesktopSmokeNative]::InteractiveDesktop()) {
    Report 'NOT RUN: runner has no accessible current interactive input desktop.'
    exit 0
}

# Microsoft's 64-bit Evergreen installer presence keys, not a browser profile.
$runtime = $null
foreach ($key in @(
    'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
    'HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
)) {
    $pv = Get-ItemPropertyValue -LiteralPath $key -Name pv -ErrorAction SilentlyContinue
    if ($pv -match '^\d+\.\d+\.\d+\.\d+$' -and [version] $pv -gt [version] '0.0.0.0') {
        $runtime = $pv
        break
    }
}
if (!$runtime) {
    Report 'NOT RUN: installed Evergreen WebView2 runtime version could not be verified.'
    exit 0
}
if (@(Get-ChildItem Env:WEBVIEW2_*).Count -ne 0) {
    Report 'NOT RUN: existing WebView2 overrides would make the hosted fixture ambiguous.'
    exit 0
}
if (!$env:RUNNER_TEMP -or $ExpectedSha -cnotmatch '^[A-F0-9]{64}$') {
    throw 'Missing verified hosted PE receipt.'
}
$binary = Join-Path $env:RUNNER_TEMP 'stream-io-wry-geometry/x86_64-pc-windows-msvc/debug/examples/stream_io_geometry.exe'
if ((Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash -cne $ExpectedSha) {
    throw 'Refusing to start a binary outside the verified build.'
}

$root = Join-Path $env:RUNNER_TEMP ('stream-io-geometry-' + [guid]::NewGuid().ToString('N'))
$profile = Join-Path $root 'profile'
$childJob = [DesktopSmokeNative]::new()
try {
    New-Item -ItemType Directory -Path $root | Out-Null
    $env:STREAM_IO_GEOMETRY_ROOT = $root
    $env:WEBVIEW2_USER_DATA_FOLDER = $profile
    $childJob.Start($binary, $root)
    Remove-Item Env:STREAM_IO_GEOMETRY_ROOT, Env:WEBVIEW2_USER_DATA_FOLDER

    if (!$childJob.Child.WaitForExit(20000)) {
        throw 'Same-window fixture exceeded its job watchdog.'
    }
    if ($childJob.Child.ExitCode -ne 0) {
        throw "Fixture exited with status $($childJob.Child.ExitCode)."
    }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($childJob.ActiveProcesses() -ne 0 -and $timer.Elapsed.TotalSeconds -lt 8) {
        Start-Sleep -Milliseconds 200
    }
    if ($childJob.ActiveProcesses() -ne 0) { throw 'Owned WebView2 processes did not exit naturally.' }
    if (!(Test-Path -LiteralPath $profile -PathType Container)) { throw 'No disposable profile observed.' }
    $receipt = Get-Item -LiteralPath (Join-Path $root 'receipt')
    if ($receipt.PSIsContainer -or ($receipt.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $receipt.Length -gt 1024) { throw 'Invalid fixture receipt bounds.' }
    $lines = @(Get-Content -LiteralPath $receipt.FullName)
    $patterns = @(
        ('^WebView2 ' + [regex]::Escape($runtime) + '$'),
        '^geometry literal card loaded$',
        '^geometry initial parent=\d+x\d+ web=\[\d+, \d+, \d+, \d+\] swatch=\[\d+, \d+, \d+, \d+\]$',
        '^geometry resized parent=\d+x\d+ web=\[\d+, \d+, \d+, \d+\] swatch=\[\d+, \d+, \d+, \d+\]$',
        '^geometry minimized$',
        '^geometry restored parent=\d+x\d+ web=\[\d+, \d+, \d+, \d+\] swatch=\[\d+, \d+, \d+, \d+\]$',
        '^PASS: same-window geometry and owned handle teardown$'
    )
    if ($lines.Count -ne $patterns.Count) { throw 'Unexpected fixture receipt order or size.' }
    for ($i = 0; $i -lt $patterns.Count; $i++) {
        if ($lines[$i] -cnotmatch $patterns[$i]) { throw "Invalid fixture evidence at row $i." }
    }
} finally {
    try {
        Remove-Item Env:STREAM_IO_GEOMETRY_ROOT, Env:WEBVIEW2_USER_DATA_FOLDER -ErrorAction SilentlyContinue
        $childJob.Dispose()
    } finally {
        for ($i = 0; $i -lt 25 -and (Test-Path -LiteralPath $root); ++$i) {
            Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $root) { Start-Sleep -Milliseconds 200 }
        }
        if (Test-Path -LiteralPath $root) { throw 'Disposable fixture profile could not be removed.' }
    }
}
$lines | ForEach-Object { Report $_ }
