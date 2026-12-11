param([Parameter(Mandatory)][string] $ExpectedSha)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:STREAM_IO_INTERACTIVE_CI -cne '1' -or
    ![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) {
    throw 'The native pane fixture is restricted to isolated interactive Windows CI runners.'
}

$ownership = Join-Path $PSScriptRoot '../../laptop-client-ui/tests/windows-shell/DesktopSmokeNative.cs'
Add-Type -Path $ownership
$labels = @(
    'entered', 'abi_and_decode_entered', 'decoded_and_released',
    'ui_thread_entered', 'class_register_entered', 'class_registered',
    'parent_create_entered', 'parent_created', 'pane_create_entered', 'pane_created',
    'show_entered', 'shown', 'paint_0_entered', 'paint_0',
    'same_frame_repaint_entered', 'same_frame_repaint_two_acks_one_unique',
    'paint_333333_entered', 'paint_333333', 'paint_666666_entered', 'paint_666666',
    'paint_1000000_entered', 'paint_1000000', 'pane_close_entered', 'pane_closed',
    'parent_close_entered', 'owned_windows_closed'
)
function Read-PhaseCount([string] $root) {
    $directory = Get-Item -LiteralPath $root
    if (!$directory.PSIsContainer -or ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Invalid fixture root.'
    }
    $journal = Get-Item -LiteralPath (Join-Path $root 'phase') -ErrorAction SilentlyContinue
    if (!$journal) { return 0 }
    if ($journal.PSIsContainer -or ($journal.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $journal.Length -gt 1024) { throw 'Invalid fixture phase file.' }
    if ($journal.Length -eq 0) { return 0 }
    $text = Get-Content -LiteralPath $journal.FullName -Raw -Encoding ascii
    if (!$text.EndsWith([string][char]10)) { throw 'Incomplete fixture phase record.' }
    $lines = @($text.Substring(0, $text.Length - 1) -csplit [string][char]10)
    if ($lines.Count -gt $labels.Count) { throw 'Invalid fixture phase count.' }
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -cne $labels[$i]) { throw 'Unexpected fixture phase order.' }
    }
    return $lines.Count
}
function Wait-OwnedDrain($job) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($job.ActiveProcesses() -ne 0 -and $timer.Elapsed.TotalSeconds -lt 4) {
        Start-Sleep -Milliseconds 100
    }
    return ($job.ActiveProcesses() -eq 0)
}
if (![DesktopSmokeNative]::InteractiveDesktop()) {
    throw 'NOT RUN: runner has no current interactive input desktop.'
}
if ($ExpectedSha -cnotmatch '^[A-F0-9]{64}$') { throw 'Missing verified PE receipt.' }
$binary = Join-Path $env:RUNNER_TEMP 'stream-io-native-pane-build/native-pane-four.exe'
if ((Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash -cne $ExpectedSha) {
    throw 'Fixture does not match the build PE receipt.'
}

$root = Join-Path $env:RUNNER_TEMP ('stream-io-native-pane-' + [guid]::NewGuid().ToString('N'))
$job = [DesktopSmokeNative]::new()
$started = $false
try {
    New-Item -ItemType Directory -Path $root | Out-Null
    $env:STREAM_IO_NATIVE_PANE_ROOT = $root
    $job.Start($binary, $root)
    $started = $true
    Remove-Item Env:STREAM_IO_NATIVE_PANE_ROOT
    if (!$job.Child.WaitForExit(20000)) { throw 'Owned native pane exceeded deadline.' }
    if ($job.Child.ExitCode -eq 77) { throw 'UNAVAILABLE: synchronous inbox codec unavailable.' }
    if ($job.Child.ExitCode -ne 0) { throw "Owned native pane exited $($job.Child.ExitCode)." }
    if (!(Wait-OwnedDrain $job)) { throw 'Owned fixture Job did not exit naturally.' }
    if ((Read-PhaseCount $root) -ne $labels.Count) { throw 'Incomplete successful pane receipt.' }
    $files = @(Get-ChildItem -LiteralPath $root -Force)
    if ($files.Count -ne 1 -or $files[0].Name -cne 'phase') { throw 'Unexpected scratch output.' }
} catch {
    $failure = $_
    if ($started) {
        try {
            if (!$job.Child.HasExited) { $job.Child.Kill() }
            if (Wait-OwnedDrain $job) {
                $count = Read-PhaseCount $root
                if ($count -gt 0) { Write-Output "Last verified native phase: $($labels[$count - 1])" }
                else { Write-Output 'No complete native phase.' }
            } else { Write-Output 'Native phase withheld: owned Job not empty.' }
        } catch { Write-Output 'Native phase unavailable or invalid.' }
    }
    throw $failure
} finally {
    Remove-Item Env:STREAM_IO_NATIVE_PANE_ROOT -ErrorAction SilentlyContinue
    $job.Dispose()
    if (Test-Path -LiteralPath $root) {
        $directory = Get-Item -LiteralPath $root
        if (!$directory.PSIsContainer -or ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Refusing cleanup of non-owned fixture root.'
        }
        for ($i = 0; $i -lt 10 -and (Test-Path -LiteralPath $root); $i++) {
            Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $root) { Start-Sleep -Milliseconds 250 }
        }
        if (Test-Path -LiteralPath $root) { throw 'Disposable fixture cleanup did not complete.' }
    }
}
Write-Output 'PASS native-only pane painted=4 first_frame_gdi_acks=2 first_frame_unique=1 ordered_pts=0,333333,666666,1000000 windows_closed=2 job_drained=true'
