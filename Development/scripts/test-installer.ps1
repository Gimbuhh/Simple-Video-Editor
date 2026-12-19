# Silent install, update and uninstall checks for the generated installer. Installs into a
# temporary folder for the current user (and, when elevated, for all users), then removes it.
# Refuses to run beside a real installation so it can never replace one.
param([string]$PackageDirectory)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'project-paths.ps1')
. (Join-Path $PSScriptRoot 'portable-package.ps1')
$editorVersion = Get-EditorVersion
$editorPackages = if ($PackageDirectory) { [IO.Path]::GetFullPath($PackageDirectory) } else { Join-Path $editorWorkspace 'Releases' }
$editorSetup = Join-Path $editorPackages (Get-EditorInstallerName $editorVersion)
Assert-EditorInstaller $editorSetup $editorVersion

$editorAppName = 'Simple Video Editor'
$editorExeName = 'Simple Video Editor.exe'
$editorUninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\SimpleVideoEditor'
$editorClasses = 'Software\Classes'
$editorVideoTypes = @('.mp4', '.mkv', '.mov', '.webm', '.avi', '.m4v')
$editorForeignProgId = 'SimpleVideoEditor.InstallerTest.Other'
$editorChecks = 0
function Assert-Installer($Condition, [string]$Description) {
    if (!$Condition) { throw "FAIL $Description" }
    $script:editorChecks++; Write-Output "PASS $Description"
}
function Get-RegistryValue([Microsoft.Win32.RegistryKey]$Root, [string]$Path, [string]$Name) {
    $key = $Root.OpenSubKey($Path)
    if (!$key) { return $null }
    try { return $key.GetValue($Name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) } finally { $key.Dispose() }
}
function Test-RegistryValue([Microsoft.Win32.RegistryKey]$Root, [string]$Path, [string]$Name) {
    $key = $Root.OpenSubKey($Path)
    if (!$key) { return $false }
    try { return $key.GetValueNames() -contains $Name } finally { $key.Dispose() }
}
function Test-RegistryKey([Microsoft.Win32.RegistryKey]$Root, [string]$Path) {
    $key = $Root.OpenSubKey($Path)
    if ($key) { $key.Dispose(); return $true }
    return $false
}
function Invoke-Setup([string[]]$Arguments) {
    # /D= must come last and stays unquoted, even with spaces.
    $process = Start-Process -FilePath $editorSetup -ArgumentList $Arguments -PassThru -Wait -WindowStyle Hidden
    return $process.ExitCode
}
function Wait-Uninstalled([Microsoft.Win32.RegistryKey]$Root, [string]$Folder) {
    # The uninstaller copies itself to %TEMP% and returns at once, as it does from Settings.
    $deadline = [DateTime]::UtcNow.AddSeconds(90)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (!(Test-RegistryKey $Root $editorUninstallKey) -and !(Test-Path -LiteralPath (Join-Path $Folder 'uninstall.exe'))) { Start-Sleep -Milliseconds 500; return }
        Start-Sleep -Milliseconds 250
    }
    throw "Uninstall did not finish within 90 s: $Folder"
}
function Get-DataSnapshot {
    $data = Join-Path $env:LOCALAPPDATA 'SimpleVideoEditor'
    if (!(Test-Path -LiteralPath $data)) { return '<none>' }
    return ((Get-ChildItem -LiteralPath $data -Force | Sort-Object Name | ForEach-Object Name) -join '|')
}
function Test-Scope([Microsoft.Win32.RegistryKey]$Root, [string]$ScopeFlag, [string]$Folder, [string]$StartMenu, [string]$Desktop, [string]$Label) {
    $exe = Join-Path $Folder $editorExeName
    $command = "`"$exe`" `"%1`""
    $dataBefore = Get-DataSnapshot
    $sveprojectBefore = Get-RegistryValue $Root "$editorClasses\.sveproject" ''

    Assert-Installer ((Invoke-Setup @('/S', $ScopeFlag, "/D=$Folder")) -eq 0) "$Label setup exits successfully"
    Assert-Installer ([Diagnostics.FileVersionInfo]::GetVersionInfo($exe).FileVersion -eq "$editorVersion.0") "$Label setup installs the current editor"
    foreach ($file in @('bin\ffmpeg.exe', 'bin\ffprobe.exe', 'bin\libmpv-2.dll', 'docs\LICENSE', 'README.txt', 'uninstall.exe')) {
        Assert-Installer (Test-Path -LiteralPath (Join-Path $Folder $file) -PathType Leaf) "$Label setup installs $file"
    }
    Assert-Installer ((Get-RegistryValue $Root $editorUninstallKey 'DisplayVersion') -eq $editorVersion) "$Label setup registers v$editorVersion in Installed apps"
    Assert-Installer ((Get-RegistryValue $Root $editorUninstallKey 'InstallLocation') -eq $Folder) "$Label setup records the chosen folder"
    Assert-Installer ((Get-RegistryValue $Root $editorUninstallKey 'UninstallString') -eq "`"$Folder\uninstall.exe`" $ScopeFlag") "$Label uninstall entry keeps its scope"
    Assert-Installer ((Get-RegistryValue $Root "Software\Microsoft\Windows\CurrentVersion\App Paths\$editorExeName" '') -eq $exe) "$Label setup registers the app path"
    Assert-Installer ((Get-RegistryValue $Root "$editorClasses\Applications\$editorExeName\shell\open\command" '') -eq $command) "$Label Open with command quotes the editor and the file"
    foreach ($type in $editorVideoTypes) {
        Assert-Installer (Test-RegistryValue $Root "$editorClasses\$type\OpenWithProgids" 'SimpleVideoEditor.Video') "$Label Open with lists the editor for $type"
    }
    Assert-Installer (!(Test-RegistryValue $Root "$editorClasses\.ts\OpenWithProgids" 'SimpleVideoEditor.Video')) "$Label Open with leaves .ts (TypeScript) files alone"
    Assert-Installer ((Get-RegistryValue $Root "$editorClasses\SimpleVideoEditor.Video\shell\open\command" '') -eq $command) "$Label video ProgID opens the file"
    $expectedProject = if ($sveprojectBefore) { $sveprojectBefore } else { 'SimpleVideoEditor.Project' }
    Assert-Installer ((Get-RegistryValue $Root "$editorClasses\.sveproject" '') -eq $expectedProject) "$Label project files open in the editor without replacing another owner"
    Assert-Installer ((Get-RegistryValue $Root 'Software\RegisteredApplications' $editorAppName) -eq 'Software\SimpleVideoEditor\Capabilities') "$Label editor appears in Default apps"
    Assert-Installer (Test-Path -LiteralPath (Join-Path $StartMenu "$editorAppName.lnk")) "$Label Start menu shortcut is created"
    Assert-Installer (!(Test-Path -LiteralPath (Join-Path $Desktop "$editorAppName.lnk"))) "$Label desktop shortcut stays optional"

    # A running editor is never closed: a silent update fails and changes nothing.
    $exeTime = (Get-Item -LiteralPath $exe).LastWriteTimeUtc
    $lock = [IO.File]::Open($exe, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    try { $code = Invoke-Setup @('/S', $ScopeFlag, "/D=$Folder") } finally { $lock.Dispose() }
    Assert-Installer ($code -ne 0) "$Label update refuses to replace a running editor (exit $code)"
    Assert-Installer ((Get-Item -LiteralPath $exe).LastWriteTimeUtc -eq $exeTime -and (Test-Path -LiteralPath (Join-Path $Folder 'uninstall.exe'))) "$Label refused update leaves the installation intact"

    # Updating over the same version keeps the user's choices and files.
    $userFile = Join-Path $Folder 'my notes.txt'
    'kept' | Set-Content -LiteralPath $userFile
    $staleFile = Join-Path $Folder 'docs\stale-from-previous-version.md'
    'stale' | Set-Content -LiteralPath $staleFile
    Assert-Installer ((Invoke-Setup @('/S', $ScopeFlag, "/D=$Folder")) -eq 0) "$Label update over an existing installation succeeds"
    Assert-Installer ((Test-Path -LiteralPath $exe) -and (Test-RegistryValue $Root "$editorClasses\.mp4\OpenWithProgids" 'SimpleVideoEditor.Video')) "$Label update keeps the editor and its Open with entries"
    Assert-Installer ((Test-Path -LiteralPath $userFile) -and (Test-Path -LiteralPath $staleFile)) "$Label update never deletes files setup did not install"
    Remove-Item -LiteralPath $staleFile

    $uninstall = Start-Process -FilePath (Join-Path $Folder 'uninstall.exe') -ArgumentList @('/S', $ScopeFlag) -PassThru -Wait -WindowStyle Hidden
    Assert-Installer ($uninstall.ExitCode -eq 0) "$Label uninstaller starts successfully"
    Wait-Uninstalled $Root $Folder
    Assert-Installer (!(Test-Path -LiteralPath $exe) -and !(Test-Path -LiteralPath (Join-Path $Folder 'bin'))) "$Label uninstall removes the editor"
    Assert-Installer (@(Get-ChildItem -LiteralPath $Folder -Force | ForEach-Object Name) -join '|' -eq 'my notes.txt') "$Label uninstall keeps files it did not install"
    Assert-Installer (!(Test-RegistryKey $Root "$editorClasses\Applications\$editorExeName") -and !(Test-RegistryKey $Root "$editorClasses\SimpleVideoEditor.Video") -and !(Test-RegistryKey $Root "$editorClasses\SimpleVideoEditor.Project")) "$Label uninstall removes the editor's file types"
    foreach ($type in $editorVideoTypes) {
        Assert-Installer (!(Test-RegistryValue $Root "$editorClasses\$type\OpenWithProgids" 'SimpleVideoEditor.Video')) "$Label uninstall removes Open with for $type"
    }
    Assert-Installer ((Get-RegistryValue $Root "$editorClasses\.sveproject" '') -eq $sveprojectBefore) "$Label uninstall restores the project file owner"
    Assert-Installer (!(Test-RegistryValue $Root 'Software\RegisteredApplications' $editorAppName) -and !(Test-RegistryKey $Root 'Software\SimpleVideoEditor') -and !(Test-RegistryKey $Root "Software\Microsoft\Windows\CurrentVersion\App Paths\$editorExeName")) "$Label uninstall removes Default apps and app path entries"
    Assert-Installer (!(Test-Path -LiteralPath (Join-Path $StartMenu "$editorAppName.lnk"))) "$Label uninstall removes the Start menu shortcut"
    Assert-Installer ((Get-DataSnapshot) -eq $dataBefore) "$Label silent uninstall keeps settings, recovery data and previews"
    Remove-Item -LiteralPath $userFile
    Remove-Item -LiteralPath $Folder
}

$editorElevated = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$editorCurrentUser = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::CurrentUser, [Microsoft.Win32.RegistryView]::Registry64)
$editorMachine = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine, [Microsoft.Win32.RegistryView]::Registry64)
foreach ($editorRoot in @($editorCurrentUser, $editorMachine)) {
    if ((Test-RegistryKey $editorRoot $editorUninstallKey) -or (Test-RegistryKey $editorRoot "$editorClasses\Applications\$editorExeName") -or (Test-RegistryKey $editorRoot "$editorClasses\SimpleVideoEditor.Video") -or (Test-RegistryKey $editorRoot 'Software\SimpleVideoEditor')) {
        throw "Simple Video Editor is installed or registered in $($editorRoot.Name). Run this check on a PC or account without it."
    }
}

$editorTests = Join-Path $editorDevelopment ('artifacts/installer-checks-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $editorTests -Force | Out-Null

# Local Releases keeps only the current installer pair, replaced only by a verified one.
$editorRetention = Join-Path $editorTests 'Releases'
$editorDamaged = Join-Path $editorTests 'damaged'
New-Item -ItemType Directory -Path $editorRetention, $editorDamaged -Force | Out-Null
foreach ($editorName in @('SimpleVideoEditor-0.0.1-win-x64-setup.exe', 'SimpleVideoEditor-0.0.1-win-x64-setup.exe.sha256')) { 'previous installer' | Set-Content -LiteralPath (Join-Path $editorRetention $editorName) }
'unrelated data' | Set-Content -LiteralPath (Join-Path $editorRetention 'SimpleVideoEditor-0.0.1-win-x64.zip')
$editorDamagedSetup = Join-Path $editorDamaged (Get-EditorInstallerName $editorVersion)
Copy-Item -LiteralPath $editorSetup -Destination $editorDamagedSetup
Copy-Item -LiteralPath ($editorSetup + '.sha256') -Destination ($editorDamagedSetup + '.sha256')
$editorBytes = [IO.File]::ReadAllBytes($editorDamagedSetup); $editorBytes[$editorBytes.Length - 1] = $editorBytes[$editorBytes.Length - 1] -bxor 0xFF; [IO.File]::WriteAllBytes($editorDamagedSetup, $editorBytes)
$editorRejected = $false
try { Publish-EditorLocalInstaller $editorDamagedSetup $editorRetention $editorVersion } catch { $editorRejected = $_.Exception.Message.Contains('Installer checksum mismatch.') }
Assert-Installer ($editorRejected -and (Get-ChildItem -LiteralPath $editorRetention -File).Count -eq 3) 'A damaged installer is rejected before the previous one is removed'
Publish-EditorLocalInstaller $editorSetup $editorRetention $editorVersion
Assert-EditorCurrentInstaller $editorRetention $editorVersion
Assert-Installer (Test-Path -LiteralPath (Join-Path $editorRetention 'SimpleVideoEditor-0.0.1-win-x64.zip')) 'Installer cleanup removes only older installers and keeps other files'
Remove-Item -LiteralPath $editorRetention, $editorDamaged -Recurse -Force
# Another app's Open with entry beside the editor's must survive uninstall.
$editorForeignPath = "$editorClasses\.webm\OpenWithProgids"
$editorForeignCreated = !(Test-RegistryKey $editorCurrentUser $editorForeignPath)
$editorWebmCreated = !(Test-RegistryKey $editorCurrentUser "$editorClasses\.webm")
$editorForeignKey = $editorCurrentUser.CreateSubKey($editorForeignPath)
$editorForeignKey.SetValue($editorForeignProgId, '', [Microsoft.Win32.RegistryValueKind]::String)
$editorForeignKey.Dispose()
try {
    Test-Scope $editorCurrentUser '/CURRENTUSER' (Join-Path ([IO.Path]::GetFullPath($editorTests)) 'Per user folder') ([Environment]::GetFolderPath('Programs')) ([Environment]::GetFolderPath('Desktop')) 'Per-user'
    Assert-Installer (Test-RegistryValue $editorCurrentUser $editorForeignPath $editorForeignProgId) "Uninstall keeps another app's Open with entry for the same type"
    if ($editorElevated) {
        Test-Scope $editorMachine '/ALLUSERS' (Join-Path ([IO.Path]::GetFullPath($editorTests)) 'All users folder') ([Environment]::GetFolderPath('CommonPrograms')) ([Environment]::GetFolderPath('CommonDesktopDirectory')) 'All-users'
    } else {
        Assert-Installer ((Invoke-Setup @('/S', '/ALLUSERS', "/D=$(Join-Path $editorTests 'Not installed')")) -eq 740) 'Silent all-users setup without administrator rights asks for elevation and installs nothing'
        Assert-Installer (!(Test-Path -LiteralPath (Join-Path $editorTests 'Not installed')) -and !(Test-RegistryKey $editorMachine $editorUninstallKey)) 'Refused all-users setup leaves no files or registration'
        Write-Output 'SKIP All-users install and uninstall (run elevated, as CI does, to cover them)'
    }
    Write-Output "All $editorChecks installer checks passed."
} finally {
    # After a failed check, remove whatever the test installed so the next run can start.
    foreach ($editorLeft in @(@('Per user folder', '/CURRENTUSER'), @('All users folder', '/ALLUSERS'))) {
        $editorLeftUninstaller = Join-Path $editorTests "$($editorLeft[0])\uninstall.exe"
        if (Test-Path -LiteralPath $editorLeftUninstaller) {
            Start-Process -FilePath $editorLeftUninstaller -ArgumentList @('/S', $editorLeft[1], "_?=$(Join-Path ([IO.Path]::GetFullPath($editorTests)) $editorLeft[0])") -Wait -WindowStyle Hidden
        }
    }
    $editorForeignKey = $editorCurrentUser.OpenSubKey($editorForeignPath, $true)
    if ($editorForeignKey) {
        $editorForeignKey.DeleteValue($editorForeignProgId, $false)
        $editorForeignEmpty = $editorForeignKey.ValueCount -eq 0 -and $editorForeignKey.SubKeyCount -eq 0
        $editorForeignKey.Dispose()
        if ($editorForeignCreated -and $editorForeignEmpty) { $editorCurrentUser.DeleteSubKey($editorForeignPath, $false) }
    }
    $editorWebm = $editorCurrentUser.OpenSubKey("$editorClasses\.webm")
    if ($editorWebm) {
        $editorWebmEmpty = $editorWebm.ValueCount -eq 0 -and $editorWebm.SubKeyCount -eq 0
        $editorWebm.Dispose()
        if ($editorWebmCreated -and $editorWebmEmpty) { $editorCurrentUser.DeleteSubKey("$editorClasses\.webm", $false) }
    }
    $editorCheckedTests = [IO.Path]::GetFullPath($editorTests)
    if (!$editorCheckedTests.StartsWith([IO.Path]::GetFullPath((Join-Path $editorDevelopment 'artifacts')) + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Installer test cleanup escapes artifacts.' }
    if (Test-Path -LiteralPath $editorCheckedTests) { Remove-Item -LiteralPath $editorCheckedTests -Recurse -Force -ErrorAction SilentlyContinue }
}
