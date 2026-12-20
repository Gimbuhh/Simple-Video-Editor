<#
.SYNOPSIS
    Compares process resources of two portable app builds (for example the
    published v1.2.0 ZIP and a candidate App folder).

.DESCRIPTION
    Each case launches the app through ordinary filename startup with an
    isolated LOCALAPPDATA, waits for the main window, settles, samples, and
    closes the window normally. Cases alternate between builds and reverse
    order on even samples to reduce first/last bias.

    Recorded per sample: time until the main window is visible, CPU (% of one
    logical core), working set, private commit, dedicated and shared GPU
    memory (Windows "GPU Process Memory" counters), handle and thread counts.

    Scope: process-only, at the default window size. The empty and *-preview
    cases are idle (paused). The *-playing cases start timeline playback with
    Space, posted to the editor's own window, and need a recording of at least
    30 seconds; they also record GPU engine utilization. Child processes,
    export speed and physical display latency are excluded.
    OS file cache and system load are uncontrolled. Works in Windows
    PowerShell 5.1 and PowerShell 7.
#>
param(
    [Parameter(Mandatory)][string]$BaselineApp,
    [Parameter(Mandatory)][string]$CandidateApp,
    [Parameter(Mandatory)][string]$Source,
    [string]$BaselineLabel = 'baseline',
    [string]$CandidateLabel = 'candidate',
    [ValidateRange(1, 9)][int]$Samples = 3,
    [ValidateRange(5, 60)][int]$SettleSeconds = 10,
    [ValidateRange(3, 30)][int]$MeasureSeconds = 6,
    [ValidateSet('empty', 'native-preview', 'software-preview', 'native-playing', 'software-playing')]
    [string[]]$Cases = @('empty', 'native-preview', 'software-preview')
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'project-paths.ps1')
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class EditorMeasureWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Bounds { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Bounds bounds);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    // Space down and up, with its scan code, posted to one window only.
    public static void PressSpace(IntPtr window) {
        PostMessage(window, 0x0100, (IntPtr)0x20, (IntPtr)0x00390001);
        PostMessage(window, 0x0101, (IntPtr)0x20, (IntPtr)unchecked((int)0xC0390001));
    }
}
'@
$root = Join-Path $editorDevelopment ('artifacts/build-comparison/' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root -Force | Out-Null
$Source = [IO.Path]::GetFullPath($Source)
$sourceHash = (Get-FileHash -LiteralPath $Source -Algorithm SHA256).Hash
$apps = @{}
foreach ($entry in @(@($BaselineLabel, $BaselineApp), @($CandidateLabel, $CandidateApp))) {
    $directory = [IO.Path]::GetFullPath($entry[1])
    $exe = Join-Path $directory 'Simple Video Editor.exe'
    if (!(Test-Path -LiteralPath $exe)) { throw "Missing app executable: $exe" }
    $apps[$entry[0]] = @{
        directory = $directory; exe = $exe
        version = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe).FileVersion
        executableSha256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
        executableBytes = (Get-Item -LiteralPath $exe).Length
        bundleBytes = (Get-ChildItem -LiteralPath $directory -File -Recurse | Measure-Object Length -Sum).Sum
    }
}
@{
    apps = $apps; source = $Source; sourceSha256 = $sourceHash; cases = $Cases
    cpu = @(Get-CimInstance Win32_Processor | Select-Object Name, NumberOfLogicalProcessors)
    gpu = @(Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion)
    scope = 'Process-only resources after settling, at the default window size; idle cases are paused, playing cases play the timeline after a posted Space key; ordinary filename startup; excludes child processes, export speed and display latency; uncontrolled OS cache and system load.'
} | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $root 'environment.json') -Encoding utf8

function Get-GpuMemory([int]$ProcessId) {
    # Counter instances are named pid_<pid>_luid_..._phys_<n>; sum every adapter.
    $result = @{ dedicated = $null; shared = $null }
    try {
        $samples = (Get-Counter -Counter @('\GPU Process Memory(*)\Dedicated Usage', '\GPU Process Memory(*)\Shared Usage') -ErrorAction Stop).CounterSamples |
            Where-Object { $_.InstanceName -like "pid_$($ProcessId)_*" }
        $result.dedicated = ($samples | Where-Object { $_.Path -like '*dedicated usage' } | Measure-Object CookedValue -Sum).Sum
        $result.shared = ($samples | Where-Object { $_.Path -like '*shared usage' } | Measure-Object CookedValue -Sum).Sum
    } catch { }
    $result
}

function Get-GpuEngines([int]$ProcessId) {
    # Utilization per engine type (3D, VideoDecode, Copy, ...), summed over this process.
    $result = @{}
    try {
        foreach ($sample in (Get-Counter -Counter '\GPU Engine(*)\Utilization Percentage' -ErrorAction Stop).CounterSamples) {
            if ($sample.InstanceName -like "pid_$($ProcessId)_*" -and $sample.InstanceName -match 'engtype_(.+)$') {
                $result[$Matches[1]] = [double]$result[$Matches[1]] + $sample.CookedValue
            }
        }
    } catch { }
    $result
}

$labels = @($BaselineLabel, $CandidateLabel)
$plan = foreach ($case in $Cases) { foreach ($label in $labels) { @{ app = $label; case = $case } } }
$rows = @()
foreach ($sample in 1..$Samples) {
    $order = if ($sample % 2) { $plan } else { @($plan)[($plan.Count - 1)..0] }
    foreach ($item in $order) {
        $app = $apps[$item.app]
        $run = Join-Path $root "$($item.app)-$($item.case)-$sample"
        New-Item -ItemType Directory -Path $run -Force | Out-Null
        $project = Join-Path $run 'measure-project.sveproject'
        $document = @{ Version = 1; Sources = @(); Clips = @() }
        $playing = $item.case -like '*-playing'
        if ($item.case -ne 'empty') {
            $document.Sources = @($Source)
            $document.Clips = @(@{ Path = $Source; Start = $(if ($playing) { 0.0 } else { 0.5 }); End = $(if ($playing) { 29.5 } else { 2.5 }); TimelineStart = 0.0 })
        }
        $document | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $project -Encoding utf8
        $arguments = '"' + $project + '"'
        if ($item.case -like 'software-*') { $arguments += ' --software-preview' }
        $info = New-Object Diagnostics.ProcessStartInfo
        $info.FileName = $app.exe
        $info.Arguments = $arguments
        $info.WorkingDirectory = $app.directory
        $info.UseShellExecute = $false
        $info.EnvironmentVariables['LOCALAPPDATA'] = (Join-Path $run 'local-data')
        $process = $null
        $closed = $false
        try {
            $clock = [Diagnostics.Stopwatch]::StartNew()
            $process = [Diagnostics.Process]::Start($info)
            $windowMs = $null
            while ($clock.Elapsed.TotalSeconds -lt 30) {
                Start-Sleep -Milliseconds 25
                $process.Refresh()
                if ($process.HasExited) { throw 'Measured process exited during startup.' }
                if ($process.MainWindowHandle -ne [IntPtr]::Zero -and [EditorMeasureWindow]::IsWindowVisible($process.MainWindowHandle)) {
                    $windowMs = $clock.Elapsed.TotalMilliseconds
                    break
                }
            }
            if ($null -eq $windowMs) { throw 'Main window did not appear within 30 seconds.' }
            Start-Sleep -Seconds $SettleSeconds
            $process.Refresh()
            if ($process.HasExited) { throw 'Measured process exited before sampling.' }
            $window = $process.MainWindowHandle
            if (![EditorMeasureWindow]::IsWindowVisible($window) -or [EditorMeasureWindow]::IsIconic($window)) { throw 'Window was hidden or minimized; sample excluded.' }
            if ($playing) {
                [EditorMeasureWindow]::PressSpace($window)
                Start-Sleep -Seconds 1
            }
            $cpuStart = $process.TotalProcessorTime.TotalMilliseconds
            $measure = [Diagnostics.Stopwatch]::StartNew()
            $memory = @()
            $engines = @()
            foreach ($tick in 1..$MeasureSeconds) {
                Start-Sleep -Seconds 1
                $process.Refresh()
                if ($process.HasExited) { throw 'Measured process exited during sampling.' }
                $gpu = Get-GpuMemory $process.Id
                if ($playing) { $engines += , (Get-GpuEngines $process.Id) }
                $memory += @{
                    privateBytes = $process.PrivateMemorySize64; workingSet = $process.WorkingSet64
                    gpuDedicated = $gpu.dedicated; gpuShared = $gpu.shared
                    handles = $process.HandleCount; threads = $process.Threads.Count
                }
            }
            $measure.Stop()
            # The clip plays for 29.5 s from the Space key; later samples would include the stop.
            if ($playing -and $measure.Elapsed.TotalSeconds -gt 26) { throw 'Playing sample outlasted the clip; lower -MeasureSeconds.' }
            $cpu = $process.TotalProcessorTime.TotalMilliseconds - $cpuStart
            $bounds = New-Object EditorMeasureWindow+Bounds
            $hasBounds = [EditorMeasureWindow]::GetClientRect($window, [ref]$bounds)
            $average = { param($name) ($memory | ForEach-Object { $_[$name] } | Where-Object { $null -ne $_ } | Measure-Object -Average).Average }
            $row = @{
                app = $item.app; case = $item.case; sample = $sample
                windowVisibleMs = $windowMs
                cpuPercentOfOneCore = 100 * $cpu / $measure.Elapsed.TotalMilliseconds
                privateBytes = & $average 'privateBytes'; workingSet = & $average 'workingSet'
                gpuDedicatedBytes = & $average 'gpuDedicated'; gpuSharedBytes = & $average 'gpuShared'
                handles = & $average 'handles'; threads = & $average 'threads'
                gpuEngines = $(if ($engines.Count) { $total = @{}; foreach ($e in $engines) { foreach ($k in $e.Keys) { $total[$k] = [double]$total[$k] + $e[$k] / $engines.Count } }; $total } else { @{} })
                clientSize = $(if ($hasBounds) { @(($bounds.Right - $bounds.Left), ($bounds.Bottom - $bounds.Top)) } else { @() })
            }
            if (!$process.CloseMainWindow()) { throw 'Owned window could not be closed normally.' }
            if (!$process.WaitForExit(15000)) { throw 'Owned process did not close.' }
            $closed = $true
            $row.exitCode = $process.ExitCode
            $rows += $row
            $rows | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $root 'samples.json') -Encoding utf8
            Write-Output ("{0,-10} {1,-17} #{2}: window {3,6:N0} ms, CPU {4,5:N2} %, WS {5,7:N1} MiB, private {6,7:N1} MiB, GPU {7,7:N1} MiB" -f $item.app, $item.case, $sample, $windowMs, $row.cpuPercentOfOneCore, ($row.workingSet / 1MB), ($row.privateBytes / 1MB), ($row.gpuDedicatedBytes / 1MB))
        } finally {
            # Only the exact child created above is ever stopped, and only on failure.
            if (!$closed -and $process -and !$process.HasExited) { $process.Kill(); $process.WaitForExit() }
        }
    }
}
foreach ($app in $apps.Values) {
    if ((Get-FileHash -LiteralPath $app.exe -Algorithm SHA256).Hash -ne $app.executableSha256) { throw 'Measurement changed an executable.' }
}
if ((Get-FileHash -LiteralPath $Source -Algorithm SHA256).Hash -ne $sourceHash) { throw 'Measurement changed its source.' }
$summary = @($rows | Group-Object { "$($_.app)|$($_.case)" } | ForEach-Object {
    $group = $_.Group
    $mean = { param($name) ($group | ForEach-Object { $_[$name] } | Where-Object { $null -ne $_ } | Measure-Object -Average).Average }
    [ordered]@{
        app = $group[0].app; case = $group[0].case; samples = $group.Count
        windowVisibleMs = & $mean 'windowVisibleMs'
        cpuOneCorePercent = & $mean 'cpuPercentOfOneCore'
        workingSetMiB = (& $mean 'workingSet') / 1MB
        privateCommitMiB = (& $mean 'privateBytes') / 1MB
        gpuDedicatedMiB = (& $mean 'gpuDedicatedBytes') / 1MB
        gpuSharedMiB = (& $mean 'gpuSharedBytes') / 1MB
        handles = & $mean 'handles'; threads = & $mean 'threads'
    }
})
$summary | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $root 'summary.json') -Encoding utf8
$summary | ForEach-Object { [pscustomobject]$_ } | Format-Table app, case, samples, @{n = 'window ms'; e = { '{0:N0}' -f $_.windowVisibleMs } }, @{n = 'CPU %'; e = { '{0:N2}' -f $_.cpuOneCorePercent } }, @{n = 'WS MiB'; e = { '{0:N1}' -f $_.workingSetMiB } }, @{n = 'private MiB'; e = { '{0:N1}' -f $_.privateCommitMiB } }, @{n = 'GPU ded MiB'; e = { '{0:N1}' -f $_.gpuDedicatedMiB } }, @{n = 'GPU shr MiB'; e = { '{0:N1}' -f $_.gpuSharedMiB } }, threads -AutoSize | Out-String -Width 200
Write-Output "Comparison evidence: $root"
