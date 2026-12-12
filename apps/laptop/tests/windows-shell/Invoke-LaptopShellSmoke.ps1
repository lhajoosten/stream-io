param(
    [string] $Image,
    [string] $ExpectedSha,
    [long] $Hwnd = 0,
    [int] $OwnedPid = 0,
    [switch] $LayoutProbe,
    [switch] $MediaProbe,
    [switch] $PrivatePreview,
    [switch] $StatusProof
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:STREAM_IO_INTERACTIVE_CI -cne '1' -or
    ![Environment]::UserInteractive -or (Get-Process -Id $PID).SessionId -eq 0) {
    throw 'The startup smoke is restricted to isolated interactive Windows CI runners.'
}
if (@($LayoutProbe, $MediaProbe, $PrivatePreview, $StatusProof).Where({ $_.IsPresent }).Count -gt 1) {
    throw 'Conflict between hosted probe modes.'
}
$ownedProbe = $LayoutProbe -or $MediaProbe -or $PrivatePreview -or $StatusProof
$sources = @(Join-Path $PSScriptRoot 'DesktopSmokeNative.cs')
if (!$Hwnd -and $LayoutProbe) { $sources += Join-Path $PSScriptRoot 'GeometryMenuSmokeNative.cs' }
if (!$Hwnd -and ($MediaProbe -or $PrivatePreview)) { $sources += Join-Path $PSScriptRoot 'FixedMediaSmokeNative.cs' }
Add-Type -Path $sources

if ($Hwnd -ne 0) {
    # Separate worker: UI Automation's out-of-process provider can block.
    if (![DesktopSmokeNative]::OwnsWindow($Hwnd, $OwnedPid)) { exit 21 }
    Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
    $root = [Windows.Automation.AutomationElement]::FromHandle([IntPtr] $Hwnd)
    if (!$root -or $root.Current.ProcessId -ne $OwnedPid) { exit 21 }
    $scope = [Windows.Automation.TreeScope]::Descendants
    $documentCondition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty,
        [Windows.Automation.ControlType]::Document)
    $expectedText = if ($StatusProof) {
        @('Fixed preview status audit', 'Fixed preview audit listener ready',
            'Received fixed preview ready', 'Received fixed preview playing')
    } else {
        'Connect to your gaming PC'
        'Confirm both devices'
        'Stop or try again'
        if (!$ownedProbe) {
            # The native menu publishes this exact status after reading the empty profile.
            'Open First Run on both devices. Enter the code on the laptop, then refresh pairing here.'
        }
    }
    $hasDocument = $false
    $statusMask = 0
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    while ($deadline.Elapsed.TotalSeconds -lt 12) {
        if (![DesktopSmokeNative]::OwnsWindow($Hwnd, $OwnedPid)) { exit 21 }
        $document = $root.FindFirst($scope, $documentCondition)
        if ($document) {
            $hasDocument = $true
            $present = $true
            $statusMask = 0
            for ($index = 0; $index -lt $expectedText.Count; $index++) {
                $text = $expectedText[$index]
                $condition = [Windows.Automation.PropertyCondition]::new(
                    [Windows.Automation.AutomationElement]::NameProperty, $text)
                if (!$document.FindFirst($scope, $condition)) {
                    $present = $false
                } elseif ($StatusProof) {
                    $statusMask = $statusMask -bor (1 -shl $index)
                }
            }
            if ($present) { exit 0 }
        }
        Start-Sleep -Milliseconds 250
    }
    # The audit reports only a fixed presence mask (heading, listener,
    # Ready, Playing), never arbitrary accessibility text.
    if ($hasDocument -and $StatusProof) { exit (32 + $statusMask) }
    if ($hasDocument) { exit 22 } # provider responded but content was wrong
    exit 20                      # document accessibility unavailable
}

function Wait-OwnedPreviewTitle($Child, [long] $Window, [string] $Expected) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $Child.Refresh()
        if ($Child.HasExited -or ![DesktopSmokeNative]::OwnsWindow($Window, $Child.Id)) {
            throw 'Private preview lost its owned window.'
        }
        if ($Child.MainWindowTitle -ceq $Expected) { return }
        Start-Sleep -Milliseconds 50
    } while ($clock.Elapsed.TotalSeconds -lt 6)
    throw 'Private preview did not publish the expected finite native status.'
}

function Report([string] $line) {
    Write-Output $line
    if ($env:GITHUB_STEP_SUMMARY) { Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Value $line }
}

if (![DesktopSmokeNative]::InteractiveDesktop()) {
    Report 'NOT RUN: runner has no accessible current interactive input desktop.'
    if ($ownedProbe) { exit 78 }
    exit 0
}

# Microsoft's published Evergreen presence keys for 64-bit Windows. Only read
# the installer version; do not inspect any browser or existing app profile.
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
    if ($ownedProbe) { exit 78 }
    exit 0
}

if (!$env:RUNNER_TEMP -or $ExpectedSha -cnotmatch '^[A-F0-9]{64}$') {
    throw 'Missing verified hosted PE receipt.'
}
$resolved = (Resolve-Path -LiteralPath $Image).Path
$name = if ($StatusProof) { 'stream-io-status-proof.exe' }
    elseif ($MediaProbe) { 'stream-io-media-probe.exe' }
    elseif ($LayoutProbe) { 'stream-io-layout-probe.exe' }
    else { 'stream-io-laptop-shell.exe' }
$target = if ($StatusProof) { 'stream-io-tauri-status' }
    elseif ($PrivatePreview) { 'stream-io-tauri-private-ui' }
    else { 'stream-io-tauri' }
$expected = Join-Path $env:RUNNER_TEMP "$target\x86_64-pc-windows-msvc\release\$name"
if ($resolved -ne $expected -or (Get-FileHash -LiteralPath $resolved -Algorithm SHA256).Hash -cne $ExpectedSha) {
    throw 'Refusing to launch a binary outside the verified release build.'
}
foreach ($override in 'WEBVIEW2_BROWSER_EXECUTABLE_FOLDER', 'WEBVIEW2_USER_DATA_FOLDER',
    'WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS', 'WEBVIEW2_RELEASE_CHANNEL_PREFERENCE',
    'WEBVIEW2_CHANNEL_SEARCH_KIND', 'WEBVIEW2_RELEASE_CHANNELS', 'WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER',
    'WEBVIEW2_WAIT_FOR_SCRIPT_DEBUGGER') {
    if ([Environment]::GetEnvironmentVariable($override)) {
        Report 'NOT RUN: preexisting WebView2 override would make the smoke ambiguous.'
        if ($ownedProbe) { exit 78 }
        exit 0
    }
}

$temp = Join-Path $env:RUNNER_TEMP ('stream-io-shell-smoke-' + [Guid]::NewGuid().ToString('N'))
$profile = Join-Path $temp 'profile'
$pairingRoot = Join-Path $temp 'local-app-data'
$childJob = [DesktopSmokeNative]::new()
$ax = $null
try {
    New-Item -ItemType Directory -Path $temp | Out-Null
    $localAppData = $env:LOCALAPPDATA
    try {
        $env:WEBVIEW2_USER_DATA_FOLDER = $profile
        if (!$ownedProbe) {
            New-Item -ItemType Directory -Path $pairingRoot | Out-Null
            $env:LOCALAPPDATA = $pairingRoot
        }
        $childJob.Start($resolved, $temp)
    } finally {
        Remove-Item Env:WEBVIEW2_USER_DATA_FOLDER
        if (!$ownedProbe) { $env:LOCALAPPDATA = $localAppData }
    }

    $child = $childJob.Child
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $child.Refresh()
        if ($child.HasExited) { throw 'Verified shell exited before an owned window appeared.' }
        $window = $child.MainWindowHandle.ToInt64()
        if ([DesktopSmokeNative]::OwnsWindow($window, $child.Id)) { break }
        Start-Sleep -Milliseconds 250
    } while ($timer.Elapsed.TotalSeconds -lt 20)
    if (![DesktopSmokeNative]::OwnsWindow($window, $child.Id)) {
        throw 'Verified shell did not create an owned window before the deadline.'
    }

    if ($LayoutProbe) {
        # Defer the live controls check until the probe has remeasured both
        # restored rectangles. Do not read receipt contents until Job drain.
        $receiptPath = Join-Path $temp 'tauri-layout-receipt'
        do {
            if ($child.HasExited -or $timer.Elapsed.TotalSeconds -ge 20) {
                throw 'Hosted geometry did not reach restored-layout verification before the startup deadline.'
            }
            if (Test-Path -LiteralPath $receiptPath -PathType Leaf) { break }
            Start-Sleep -Milliseconds 100
        } while ($true)
    }

    if ($PrivatePreview -or $StatusProof) {
        # Both standalone jobs can expose the main HWND before cold WebView2
        # startup finishes. Scope the wait to that window, never the status
        # proof's hidden sibling. UIA still has to verify the exact content.
        $probe = if ($StatusProof) { 'Status proof' } else { 'Private preview' }
        $startup = [Diagnostics.Stopwatch]::StartNew()
        do {
            if ($startup.Elapsed.TotalSeconds -ge 45) {
                throw "$probe WebView child did not become visible within 45 seconds."
            }
            if ($childJob.HasVisibleWebViewChild($window)) { break }
            Start-Sleep -Milliseconds 100
        } while ($true)
        Write-Output "$probe WebView child visible $($startup.ElapsedMilliseconds) ms after window discovery."
    }

    $worker = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $self = '"' + $PSCommandPath + '"'
    $probeArgument = if ($StatusProof) { ' -StatusProof' }
        elseif ($LayoutProbe) { ' -LayoutProbe' }
        elseif ($MediaProbe) { ' -MediaProbe' }
        elseif ($PrivatePreview) { ' -PrivatePreview' }
        else { '' }
    $ax = Start-Process -FilePath $worker -ArgumentList "-NoLogo -NoProfile -NonInteractive -File $self -Hwnd $window -OwnedPid $($child.Id)$probeArgument" -WindowStyle Hidden -PassThru
    $code = 20
    if ($ax.WaitForExit(17000)) {
        $code = $ax.ExitCode
        Write-Output "Scoped accessibility worker exited with status $code."
    } else {
        # Release an unresponsive provider call before asking the app to close.
        $ax.Kill()
        if (!$ax.WaitForExit(3000)) { throw 'Owned accessibility worker did not stop.' }
        Write-Output 'Scoped accessibility worker timed out before the close request.'
    }

    if (!$ownedProbe) {
        $child.Refresh()
        if ($child.MainWindowTitle -cne 'Stream I/O — Connection test (no media)') {
            throw 'The default shell did not start native connection mode.'
        }
        if (Test-Path -LiteralPath (Join-Path $pairingRoot 'StreamIO')) {
            throw 'Launching the shell created local pairing data.'
        }
    }

    if ($LayoutProbe) {
        # The Job owner sends only the IDs of this exact owned Win32 menu.
        # Do not drive JavaScript, synthetic keyboard input, or other windows.
        if ($code -ne 0) { throw 'Hosted native intent probe requires the bundled connection instructions.' }
        [GeometryMenuSmokeNative]::Run($childJob, $window)
        $intentPath = Join-Path $temp 'tauri-native-intent-receipt'
        $intents = [Diagnostics.Stopwatch]::StartNew()
        do {
            if ($child.HasExited -or $intents.Elapsed.TotalSeconds -ge 5) {
                throw 'Expected the fixed owned native menu intent receipt.'
            }
            if (Test-Path -LiteralPath $intentPath -PathType Leaf) { break }
            Start-Sleep -Milliseconds 100
        } while ($true)
    }

    if ($MediaProbe) {
        if ($code -ne 0) { throw 'Hosted media probe requires the bundled connection instructions.' }
        $mediaReceipts = [ordered]@{
            'media-worker-pending' = 'synthetic_worker_pending=1 paints=0'
            'media-pending-stopped' = 'worker_pending_during_stop=1 paints=0'
            'media-pending-restart-denied' = 'restart_denied=1 worker_pending=1'
            'media-stale-joined' = 'worker_joined=1 stale_discarded=1 paints=0 restart_available=1'
            'media-setup-failed' = 'setup_failed_after_attach=1 paints=0 pane_released=1'
            'media-first-painted' = 'native_first_paint=1 pts=0'
            'media-stopped' = 'stopped=1 pane_released=1'
            'media-restart-first' = 'native_restart_first=1 pts=0'
            'media-resized' = 'native_resized_split=1 paints=1'
            'media-minimized' = 'native_minimized=1 paints=1'
            'media-restored' = 'native_restored_split=1 paints_before_resume=1'
            'media-completed' = 'fresh_paints=4 ordered_pts=0,333333,666666,1000000 pane_released=1'
            'media-close-active' = 'native_active_at_close=1 pts=0'
            'media-closed' = 'worker_joined=1 cache_released=1 timer_disarmed=1'
        }
        $mediaActions = [ordered]@{
            'media-worker-pending' = 'play'
            'media-pending-stopped' = 'stop'
            'media-pending-restart-denied' = 'play'
            'media-stale-joined' = 'none'
            'media-first-painted' = 'play'
            'media-stopped' = 'stop'
            'media-restart-first' = 'play'
            'media-resized' = 'resize'
            'media-minimized' = 'minimize'
            'media-restored' = 'restore'
            'media-completed' = 'none'
            'media-setup-failed' = 'play'
            'media-close-active' = 'play'
        }
        foreach ($item in $mediaActions.GetEnumerator()) {
            switch ($item.Value) {
                'play' { [FixedMediaSmokeNative]::Send($childJob, $window, $true) }
                'stop' { [FixedMediaSmokeNative]::Send($childJob, $window, $false) }
                'resize' { [FixedMediaSmokeNative]::Resize($childJob, $window) }
                'minimize' { [FixedMediaSmokeNative]::Visibility($childJob, $window, $true) }
                'restore' { [FixedMediaSmokeNative]::Visibility($childJob, $window, $false) }
                'none' { }
                default { throw 'Unexpected fixed media action.' }
            }
            $marker = $item.Key
            $phase = [Diagnostics.Stopwatch]::StartNew()
            do {
                if ($child.HasExited -or $phase.Elapsed.TotalSeconds -ge 8) {
                    throw "Owned fixed-media step did not finish: $marker."
                }
                if (Test-Path -LiteralPath (Join-Path $temp $marker) -PathType Leaf) { break }
                Start-Sleep -Milliseconds 100
            } while ($true)
        }
    }

    if ($PrivatePreview) {
        function Assert-OwnedDiagnostics([string] $Phase) {
            # Inspect only the fixed read-only menu on the original owned
            # HWND. Never copy menu text into the runner log on a mismatch.
            $rows = [FixedMediaSmokeNative]::Diagnostics($childJob, $window)
            if ($rows[0] -cne 'Source    Synthetic fixed clip (slow motion)' -or
                $rows[1] -cne "Phase    $Phase" -or $rows[2] -cne 'Health    Unknown (short clip)' -or
                $rows[6] -cne 'Network RTT    Unavailable' -or
                $rows[7] -cne 'TCP retransmissions    Unavailable' -or
                $rows[8] -cne 'Packet loss    Unavailable' -or
                $rows[9] -cne 'Media arrival variation    Unavailable' -or
                $rows[10] -cne 'Capture-to-presentation latency    Unavailable') {
                throw "Unexpected private diagnostic fields during $Phase."
            }
            if ($Phase -ceq 'Complete') {
                if ($rows[3] -cnotmatch '^Sample age    [0-9]+ ms at completion$' -or
                    $rows[4] -cne 'Unique software markers    4' -or
                    $rows[5] -cnotmatch '^Presentation cadence    [0-9]+\.[0-9]{2} fps over [1-9][0-9]* ms$') {
                    throw 'Missing final fixed software marker evidence.'
                }
            } elseif ($Phase -ceq 'Playing') {
                if ($rows[3] -cne 'Sample age    < 1 s' -or
                    $rows[4] -cnotmatch '^Unique software markers    [1-3]$') {
                    throw 'Expected fresh fixed software markers after restart.'
                }
            } elseif ($rows[3] -cne 'Sample age    Unknown (no marker)' -or
                $rows[4] -cne 'Unique software markers    Unknown' -or
                $rows[5] -cne 'Presentation cadence    Unknown (need two markers)') {
                throw "Unexpected retained fixed software markers during $Phase."
            }
        }
        if ($code -ne 0) { throw 'Private preview requires the bundled connection instructions.' }
        Wait-OwnedPreviewTitle $child $window 'Stream I/O Laptop | Fixed preview ready'
        Assert-OwnedDiagnostics 'Idle'
        [FixedMediaSmokeNative]::SendPrivate($childJob, $window, $true)
        Wait-OwnedPreviewTitle $child $window 'Stream I/O Laptop | Playing fixed clip (slow motion)'
        [FixedMediaSmokeNative]::SendPrivate($childJob, $window, $false)
        Wait-OwnedPreviewTitle $child $window 'Stream I/O Laptop | Fixed preview stopped'
        Assert-OwnedDiagnostics 'Stopped'
        [FixedMediaSmokeNative]::SendPrivate($childJob, $window, $true)
        Wait-OwnedPreviewTitle $child $window 'Stream I/O Laptop | Fixed preview complete'
        Assert-OwnedDiagnostics 'Complete'
        [FixedMediaSmokeNative]::SendPrivate($childJob, $window, $true)
        Wait-OwnedPreviewTitle $child $window 'Stream I/O Laptop | Playing fixed clip (slow motion)'
        Assert-OwnedDiagnostics 'Playing'
    }

    # Close only the same owned HWND and separate close failures from absent AX.
    if (![DesktopSmokeNative]::OwnsWindow($window, $child.Id)) {
        throw 'Verified shell no longer owns its original window before close.'
    }
    if (!$child.CloseMainWindow()) { throw 'Could not request close of the owned window.' }
    if (!$child.WaitForExit(8000)) { throw 'Owned shell timed out after the normal close request.' }
    if ($child.ExitCode -ne 0) { throw "Owned shell exited with status $($child.ExitCode) after close." }
    if (!(Test-Path -LiteralPath $profile -PathType Container)) {
        throw 'Temporary WebView2 profile was not observed.'
    }
    $timer.Restart()
    while ($childJob.ActiveProcesses() -ne 0 -and $timer.Elapsed.TotalSeconds -lt 8) {
        Start-Sleep -Milliseconds 200
    }
    if ($childJob.ActiveProcesses() -ne 0) { throw 'Owned WebView2 processes did not exit normally.' }

    if ($StatusProof) {
        if ($code -ne 0) { throw 'Owned WebView2 audit did not receive both exact finite statuses.' }
        $result = "PASS hosted one-way WebView2 status: exact main audit Ready and Playing, regular close and drained owned Job (Evergreen $runtime)."
    } elseif ($PrivatePreview) {
        $result = "PASS private normal app binary: fixed native Playing, Stop, complete restart, read-only Diagnostics with four software markers and reset, and close while active with drained Job (Evergreen $runtime)."
    } elseif ($MediaProbe) {
        foreach ($entry in $mediaReceipts.GetEnumerator()) {
            $file = Get-Item -LiteralPath (Join-Path $temp $entry.Key)
            if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
                $file.Length -ne $entry.Value.Length -or
                (Get-Content -LiteralPath $file.FullName -Raw -Encoding ascii) -cne $entry.Value) {
                throw 'Invalid owned fixed-media receipt.'
            }
        }
        $result = "PASS hosted fixed-media pending stop/stale join, setup failure with zero paints, active resize/minimize/restore, ordered restart, active close, and drained Job (Evergreen $runtime)."
    } elseif ($LayoutProbe) {
        $receipt = Get-Item -LiteralPath (Join-Path $temp 'tauri-layout-receipt')
        $marker = 'PASS hosted Tauri split layout initial-resized-minimized-restored'
        if ($receipt.PSIsContainer -or ($receipt.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $receipt.Length -ne $marker.Length -or
            (Get-Content -LiteralPath $receipt.FullName -Raw -Encoding ascii) -cne $marker -or
            $code -ne 0) {
            throw 'Geometry probe lacked the fixed native receipt or bundled connection instructions.'
        }
        $intent = Get-Item -LiteralPath (Join-Path $temp 'tauri-native-intent-receipt')
        $intentMarker = 'PASS native menu intent start-busy-stop-idle-start-stop'
        if ($intent.PSIsContainer -or ($intent.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $intent.Length -ne $intentMarker.Length -or
            (Get-Content -LiteralPath $intent.FullName -Raw -Encoding ascii) -cne $intentMarker) {
            throw 'Unexpected owned native intent receipt.'
        }
        $result = "$marker with bundled connection instructions, verified native menu intents, natural close, and drained owned Job (Evergreen $runtime)."
    } elseif ($code -eq 20) {
        $result = "NOT RUN: owned shell closed, but WebView2 document accessibility was unavailable (Evergreen $runtime)."
    } elseif ($code -eq 0) {
        $result = "PASS: exact release PE opened the bundled connection instructions, reported missing local pairing and closed normally (Evergreen $runtime)."
    } else {
        throw 'Scoped accessibility probe failed or did not match the native connection page.'
    }
} finally {
    if (Test-Path Env:WEBVIEW2_USER_DATA_FOLDER) { Remove-Item Env:WEBVIEW2_USER_DATA_FOLDER }
    try {
        if ($ax) {
            if (!$ax.HasExited) { $ax.Kill(); $null = $ax.WaitForExit(3000) }
            $ax.Dispose()
        }
    } finally { $childJob.Dispose() }
    if (Test-Path -LiteralPath $temp) {
        # The job can still be releasing file handles on a failure path.
        for ($i = 0; $i -lt 10 -and (Test-Path -LiteralPath $temp); $i++) {
            Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $temp) { Start-Sleep -Milliseconds 300 }
        }
        if (Test-Path -LiteralPath $temp) { throw 'Temporary profile cleanup did not complete.' }
    }
}
Report $result
