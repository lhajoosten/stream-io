param([Parameter(Mandatory)][string]$ExpectedSha)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:STREAM_IO_INTERACTIVE_CI -cne '1' -or
    ![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) {
    throw 'The geometry fixture is restricted to isolated interactive Windows CI runners.'
}
Add-Type -Path (Join-Path $PSScriptRoot '../laptop-client-ui/tests/windows-shell/DesktopSmokeNative.cs')

function Report([string] $line) {
    Write-Output $line
    if ($env:GITHUB_STEP_SUMMARY) { Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Value $line }
}
$phaseLabels = @(
    'entered', 'runtime_ready', 'native_windows_ready', 'webview_build_entered',
    'webview_built', 'card_wait_entered', 'card_ready', 'initial_layout_ready',
    'resized_layout_ready', 'minimized', 'restored_layout_ready', 'webview_drop_entered',
    'webview_dropped', 'owned_handles_closed', 'receipt_written'
)

function Get-PhaseDiagnostic([string] $Journal) {
    $missing = 'Diagnostic phase: no complete child marker.'
    if (!$Journal) { return $missing }
    if ($Journal.Length -gt 512 -or !$Journal.EndsWith("`n")) {
        return 'Diagnostic phase: invalid journal.'
    }
    $phases = @($Journal.Substring(0, $Journal.Length - 1) -csplit "`n")
    if ($phases.Count -gt $phaseLabels.Count) { return 'Diagnostic phase: invalid journal.' }
    $apartments = @()
    for ($i = 0; $i -lt $phases.Count; $i++) {
        $label = $phaseLabels[$i]
        if ($label -ceq 'webview_build_entered' -or $label -ceq 'webview_built') {
            if ($phases[$i] -cnotmatch "\A${label}:(sta|non_sta|not_initialized|query_failed)\z") {
                return 'Diagnostic phase: invalid journal.'
            }
            $apartments += "$label=$($Matches[1])"
        } elseif ($phases[$i] -cne $label) { return 'Diagnostic phase: invalid journal.' }
    }
    $last = $phaseLabels[$phases.Count - 1]
    $next = if ($phases.Count -eq $phaseLabels.Count) { 'process_exit' } else { $phaseLabels[$phases.Count] }
    $diagnostic = "Diagnostic phase: last=$last; next=$next."
    if ($apartments.Count) { $diagnostic += " COM apartment: $($apartments -join '; ')." }
    return $diagnostic
}

# Parser checks run before the desktop gate. Never echo test input or a journal.
$validPrefix = "entered`nruntime_ready`n"
$beforeBuild = $validPrefix + "native_windows_ready`nwebview_build_entered:not_initialized`n"
$fullJournal = (($phaseLabels -join "`n") + "`n").Replace("webview_build_entered`n", "webview_build_entered:not_initialized`n").Replace("webview_built`n", "webview_built:sta`n")
if ((Get-PhaseDiagnostic '') -cne 'Diagnostic phase: no complete child marker.' -or
    (Get-PhaseDiagnostic $validPrefix) -cne 'Diagnostic phase: last=runtime_ready; next=native_windows_ready.' -or
    (Get-PhaseDiagnostic "runtime_ready`n") -cne 'Diagnostic phase: invalid journal.' -or
    (Get-PhaseDiagnostic ("x" * 513)) -cne 'Diagnostic phase: invalid journal.' -or
    (Get-PhaseDiagnostic "entered") -cne 'Diagnostic phase: invalid journal.' -or
    (Get-PhaseDiagnostic $beforeBuild) -cne 'Diagnostic phase: last=webview_build_entered; next=webview_built. COM apartment: webview_build_entered=not_initialized.' -or
    (Get-PhaseDiagnostic ($beforeBuild + "webview_built:unexpected`n")) -cne 'Diagnostic phase: invalid journal.' -or
    (Get-PhaseDiagnostic ($beforeBuild + "webview_built`n")) -cne 'Diagnostic phase: invalid journal.' -or
    (Get-PhaseDiagnostic $fullJournal) -cne 'Diagnostic phase: last=receipt_written; next=process_exit. COM apartment: webview_build_entered=not_initialized; webview_built=sta.') {
    throw 'Phase parser self-check failed.'
}

function Read-OwnedPhaseDiagnostic([string] $Root) {
    try {
        $dir = Get-Item -LiteralPath $Root -ErrorAction Stop
        if (!$dir.PSIsContainer -or ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            return 'Diagnostic phase: invalid scratch directory.'
        }
        $file = Get-Item -LiteralPath (Join-Path $Root 'phase') -ErrorAction SilentlyContinue
        if (!$file) { return Get-PhaseDiagnostic '' }
        if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $file.Length -gt 512) {
            return 'Diagnostic phase: invalid journal.'
        }
        if ($file.Length -eq 0) { return Get-PhaseDiagnostic '' }
        return Get-PhaseDiagnostic (Get-Content -LiteralPath $file.FullName -Raw -Encoding ascii)
    } catch { return 'Diagnostic phase: owned journal unavailable.' }
}

function Report-FailedOwnedPhase($Job, [string] $Root) {
    try {
        # Keep the Job handle to prove the entire owned process set is empty.
        # If terminating the direct child cannot drain its descendants, do not read.
        if (!$Job.Child.HasExited) { $Job.Child.Kill() }
        $timer = [Diagnostics.Stopwatch]::StartNew()
        while ($Job.ActiveProcesses() -ne 0 -and $timer.Elapsed.TotalSeconds -lt 8) {
            Start-Sleep -Milliseconds 200
        }
        if ($Job.ActiveProcesses() -ne 0) {
            Report 'Diagnostic phase withheld: owned Job did not drain.'
            return
        }
        Report (Read-OwnedPhaseDiagnostic $Root)
    } catch { Report 'Diagnostic phase unavailable: could not verify owned Job drain.' }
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
$started = $false
try {
    New-Item -ItemType Directory -Path $root | Out-Null
    $env:STREAM_IO_GEOMETRY_ROOT = $root
    $env:WEBVIEW2_USER_DATA_FOLDER = $profile
    $childTimer = [Diagnostics.Stopwatch]::StartNew()
    $childJob.Start($binary, $root)
    $started = $true
    Remove-Item Env:STREAM_IO_GEOMETRY_ROOT, Env:WEBVIEW2_USER_DATA_FOLDER

    # Allow cold WebView2 construction within a single bounded launch.
    $remainingMs = [Math]::Max(0L, 60000L - $childTimer.ElapsedMilliseconds)
    $exited = $childJob.Child.WaitForExit([int]$remainingMs)
    $childTimer.Stop()
    $elapsedMs = $childTimer.ElapsedMilliseconds
    Report "Fixture child elapsed_ms=$elapsedMs"
    if (!$exited -or $elapsedMs -gt 60000) {
        throw 'Same-window fixture exceeded its 60-second job watchdog.'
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
        '^Wry build_ms=[0-9]{1,5}$',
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
    # Only the measured build_as_child call is exempt from the original budget.
    $buildMs = [int]($lines[1].Split('=')[1])
    if ($buildMs -gt $elapsedMs -or ($elapsedMs - $buildMs) -gt 20000) {
        throw "Invalid construction timing or exceeded 20-second fixture budget (build_ms=$buildMs)."
    }
    Report (Read-OwnedPhaseDiagnostic $root)
} catch {
    $failure = $_
    if ($started) { Report-FailedOwnedPhase $childJob $root }
    throw $failure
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
