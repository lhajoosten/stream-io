param([Parameter(Mandatory)][string]$Binary)
$ErrorActionPreference = 'Stop'
if (![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) {
    Write-Output 'NOT RUN: interactive Windows desktop unavailable'
    exit 0
}

# Do not inherit machine-specific WebView overrides (profile, runtime, debug flags).
Get-ChildItem Env:WEBVIEW2_* | ForEach-Object { Remove-Item -LiteralPath "Env:$($_.Name)" }
$root = Join-Path $env:RUNNER_TEMP ("stream-io-geometry-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$env:STREAM_IO_GEOMETRY_PROFILE = Join-Path $root 'profile'
$stdout = Join-Path $root 'stdout'
$stderr = Join-Path $root 'stderr'
try {
    $child = Start-Process -FilePath $Binary -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    if (!$child.WaitForExit(20000)) {
        Stop-Process -Id $child.Id -Force -ErrorAction SilentlyContinue
        if (!$child.WaitForExit(5000)) { throw 'Fixture did not exit after forced teardown.' }
        throw 'Same-window fixture exceeded its direct-process watchdog.'
    }
    $lines = @(Get-Content -LiteralPath $stdout)
    $lines | Write-Output
    Get-Content -LiteralPath $stderr | Write-Output
    if ($child.ExitCode -ne 0) { throw "Fixture exited with status $($child.ExitCode)." }
    if ($lines.Count -eq 1 -and $lines[0] -ceq 'NOT RUN: WebView2 runtime unavailable') { exit 0 }
    foreach ($pattern in '^geometry literal card loaded$', '^geometry initial ', '^geometry resized ',
             '^geometry minimized$', '^geometry restored ', '^PASS: same-window geometry and owned handle teardown$') {
        if (!($lines -cmatch $pattern)) { throw "Missing fixture evidence: $pattern" }
    }
} finally {
    Remove-Item Env:STREAM_IO_GEOMETRY_PROFILE -ErrorAction SilentlyContinue
    for ($i = 0; $i -lt 25 -and (Test-Path -LiteralPath $root); ++$i) {
        try {
            Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction Stop
        } catch {
            Start-Sleep -Milliseconds 200
        }
    }
    if (Test-Path -LiteralPath $root) { throw 'Disposable fixture profile could not be removed.' }
}
