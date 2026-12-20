param([Parameter(Mandatory)][string]$AppPath)
$ErrorActionPreference='Stop'
$editorLaunchRoot=Join-Path (Split-Path -Parent $PSScriptRoot) ('artifacts/rust-launch/'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $editorLaunchRoot -Force | Out-Null
$AppPath=[IO.Path]::GetFullPath($AppPath)
$editorLaunchHash=(Get-FileHash -LiteralPath $AppPath -Algorithm SHA256).Hash
$editorLaunchFixtureRoot=Join-Path (Split-Path -Parent $PSScriptRoot) 'artifacts/rust-playback'
$editorLaunchSources=@('sdr.mkv','pq.mkv') | ForEach-Object { Join-Path $editorLaunchFixtureRoot $_ }
$editorLaunchSourceHashes=@($editorLaunchSources | ForEach-Object { (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash })
$editorLaunchProject=Join-Path $editorLaunchRoot '編集 project with spaces.SVEPROJECT'
@{Version=1;Sources=$editorLaunchSources;Clips=@(@{Path=$editorLaunchSources[0];Start=0.123456;End=1.987654;TimelineStart=5.0})} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $editorLaunchProject -Encoding utf8
$editorLaunchProjectHash=(Get-FileHash -LiteralPath $editorLaunchProject -Algorithm SHA256).Hash
$editorLaunchPwd=[IO.Path]::GetFullPath($PWD.Path).TrimEnd('\','/')+[IO.Path]::DirectorySeparatorChar
foreach($editorLaunchCase in @('project','recordings','relative-recordings')) {
    $editorLaunchReport=Join-Path $editorLaunchRoot $editorLaunchCase
    $editorLaunchArguments=if($editorLaunchCase -eq 'project'){@($editorLaunchProject)}elseif($editorLaunchCase -eq 'relative-recordings'){@('--software-preview')+@($editorLaunchSources | ForEach-Object { $p=[IO.Path]::GetFullPath($_); if($p.StartsWith($editorLaunchPwd,[StringComparison]::OrdinalIgnoreCase)){$p.Substring($editorLaunchPwd.Length)}else{$p} })}else{@('--software-preview')+$editorLaunchSources}
    $editorLaunchProcess=$null
    $editorPreviousLaunchDir=$env:SVE_VERIFY_LAUNCH_DIRECTORY
    try {
        $env:SVE_VERIFY_LAUNCH_DIRECTORY=$editorLaunchReport
        $editorLaunchProcess=Start-Process -FilePath $AppPath -ArgumentList @($editorLaunchArguments | ForEach-Object { '"'+$_+'"' }) -WorkingDirectory $PWD -WindowStyle Hidden -PassThru
        if(!$editorLaunchProcess.WaitForExit(45000)){throw "Filename startup timed out: $editorLaunchCase"}
        if($editorLaunchProcess.ExitCode -ne 0){throw "Filename startup crashed: $editorLaunchCase"}
        $editorLaunchResult=Get-Content -LiteralPath (Join-Path $editorLaunchReport 'desktop.json') -Raw | ConvertFrom-Json
        if(!$editorLaunchResult.passed){throw "Filename startup failed: $($editorLaunchResult.failure)"}
        Write-Output "Filename startup passed: $editorLaunchCase"
    } finally {
        if($null -eq $editorPreviousLaunchDir){Remove-Item Env:SVE_VERIFY_LAUNCH_DIRECTORY -ErrorAction SilentlyContinue}else{$env:SVE_VERIFY_LAUNCH_DIRECTORY=$editorPreviousLaunchDir}
        if($editorLaunchProcess -and !$editorLaunchProcess.HasExited){$editorLaunchProcess.Kill();$editorLaunchProcess.WaitForExit()}
    }
}
# A video opened while the editor runs ("Open with" starts a second process)
# arrives in that editor as the active new tab with its clip on the timeline.
$editorHandoffReport=Join-Path $editorLaunchRoot 'open-with-running'
$editorHandoffInbox=Join-Path $editorLaunchRoot 'inbox'
$editorHandoffHost=$null;$editorHandoffOpen=$null
$editorHandoffNames=@('SVE_VERIFY_LAUNCH_DIRECTORY','SVE_QUICK_CLIP_INBOX_DIR','SVE_VERIFY_EXPECT_TABS')
$editorHandoffPrevious=@{};foreach($editorHandoffName in $editorHandoffNames){$editorHandoffPrevious[$editorHandoffName]=[Environment]::GetEnvironmentVariable($editorHandoffName)}
try {
    $env:SVE_QUICK_CLIP_INBOX_DIR=$editorHandoffInbox
    $env:SVE_VERIFY_LAUNCH_DIRECTORY=$editorHandoffReport
    $env:SVE_VERIFY_EXPECT_TABS='2'
    $editorHandoffHost=Start-Process -FilePath $AppPath -ArgumentList @('--software-preview',('"'+$editorLaunchSources[0]+'"')) -WorkingDirectory $PWD -WindowStyle Hidden -PassThru
    # The lock file exists only once the running editor has claimed the inbox.
    $editorHandoffClock=[Diagnostics.Stopwatch]::StartNew()
    while(!(Test-Path -LiteralPath (Join-Path $editorHandoffInbox 'host.lock'))){
        if($editorHandoffHost.HasExited){throw 'The running editor exited before claiming the inbox.'}
        if($editorHandoffClock.Elapsed.TotalSeconds -gt 30){throw 'The running editor did not claim the inbox.'}
        Start-Sleep -Milliseconds 100
    }
    Remove-Item Env:SVE_VERIFY_LAUNCH_DIRECTORY,Env:SVE_VERIFY_EXPECT_TABS
    $editorHandoffOpen=Start-Process -FilePath $AppPath -ArgumentList @('"'+$editorLaunchSources[1]+'"') -WorkingDirectory $PWD -WindowStyle Hidden -PassThru
    if(!$editorHandoffOpen.WaitForExit(20000)){throw 'The opened video was not handed to the running editor.'}
    if($editorHandoffOpen.ExitCode -ne 0){throw 'The Open with process crashed.'}
    if(!$editorHandoffHost.WaitForExit(60000)){throw 'The running editor timed out.'}
    if($editorHandoffHost.ExitCode -ne 0){throw 'The running editor crashed.'}
    $editorHandoffResult=Get-Content -LiteralPath (Join-Path $editorHandoffReport 'desktop.json') -Raw | ConvertFrom-Json
    if(!$editorHandoffResult.passed){throw "Open with into the running editor failed: $($editorHandoffResult.failure)"}
    $editorHandoffState=Get-Content -LiteralPath (Join-Path $editorHandoffReport 'launch-state.json') -Raw | ConvertFrom-Json
    if($editorHandoffState.tabCount -ne 2 -or !$editorHandoffState.tabs[1].active -or @($editorHandoffState.tabs[1].clips).Count -ne 1){throw 'The opened video is not the active new tab.'}
    if(@(Get-ChildItem -LiteralPath (Join-Path $editorHandoffInbox 'inbox') -File).Count){throw 'A handed-off request was left in the inbox.'}
    Write-Output 'Filename startup passed: open-with-running'
} finally {
    foreach($editorHandoffName in $editorHandoffNames){[Environment]::SetEnvironmentVariable($editorHandoffName,$editorHandoffPrevious[$editorHandoffName])}
    foreach($editorHandoffProcess in @($editorHandoffOpen,$editorHandoffHost)){if($editorHandoffProcess -and !$editorHandoffProcess.HasExited){$editorHandoffProcess.Kill();$editorHandoffProcess.WaitForExit()}}
}
if((Get-FileHash -LiteralPath $AppPath -Algorithm SHA256).Hash -ne $editorLaunchHash -or (Get-FileHash -LiteralPath $editorLaunchProject -Algorithm SHA256).Hash -ne $editorLaunchProjectHash){throw 'Filename startup changed the app or project.'}
for($editorLaunchIndex=0;$editorLaunchIndex -lt $editorLaunchSources.Count;$editorLaunchIndex++) {
    if((Get-FileHash -LiteralPath $editorLaunchSources[$editorLaunchIndex] -Algorithm SHA256).Hash -ne $editorLaunchSourceHashes[$editorLaunchIndex]){throw 'Filename startup changed a recording.'}
}
Write-Output "Filename startup reports: $editorLaunchRoot"
