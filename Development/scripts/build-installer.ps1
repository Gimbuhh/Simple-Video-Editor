# Builds SimpleVideoEditor-<version>-win-x64-setup.exe and its checksum from a verified
# portable bundle (build.ps1 output). The installer is not code-signed.
param([string]$AppDirectory, [string]$PackageDirectory)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
. (Join-Path $PSScriptRoot 'project-paths.ps1')
. (Join-Path $PSScriptRoot 'portable-package.ps1')
$editorVersion = Get-EditorVersion
$editorApp = [IO.Path]::GetFullPath($(if ($AppDirectory) { $AppDirectory } else { Join-Path $editorWorkspace 'App' }))
$editorAppExe = Join-Path $editorApp 'Simple Video Editor.exe'
if (!(Test-Path -LiteralPath $editorAppExe -PathType Leaf)) { throw 'Build the portable app first with Development/scripts/build.ps1.' }
if ([Diagnostics.FileVersionInfo]::GetVersionInfo($editorAppExe).FileVersion -ne "$editorVersion.0") { throw 'The app bundle does not match the authoritative app version.' }
$editorRoots = @(Get-ChildItem -LiteralPath $editorApp -Force | ForEach-Object Name)
if (@(Compare-Object @('Simple Video Editor.exe', 'README.txt', 'bin', 'docs') $editorRoots).Count) { throw 'The app bundle has unexpected top-level entries.' }
foreach ($editorRequired in @('bin/ffmpeg.exe', 'bin/ffprobe.exe', 'bin/libmpv-2.dll')) {
    if (!(Test-Path -LiteralPath (Join-Path $editorApp $editorRequired) -PathType Leaf)) { throw "The app bundle is missing $editorRequired." }
}

# Pinned NSIS, downloaded once into Development/.tools and checked before every use.
$editorTools = Join-Path $editorDevelopment '.tools'
$editorNsisPin = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'installer-tools.json') -Raw | ConvertFrom-Json
$editorNsisZip = Join-Path $editorTools "nsis-$($editorNsisPin.NsisVersion).zip"
$editorNsis = Join-Path $editorTools $editorNsisPin.NsisRoot
$editorMakensis = Join-Path $editorNsis 'makensis.exe'
New-Item -ItemType Directory -Path $editorTools -Force | Out-Null
if (!(Test-Path -LiteralPath $editorNsisZip) -or (Get-FileHash -LiteralPath $editorNsisZip -Algorithm SHA256).Hash -ne $editorNsisPin.NsisSha256) {
    Write-Output "Downloading NSIS $($editorNsisPin.NsisVersion)"
    # SourceForge serves the file itself, rather than a download page, to non-browser agents.
    try { Invoke-WebRequest -Uri $editorNsisPin.NsisUrl -OutFile $editorNsisZip -UserAgent 'Wget' -UseBasicParsing }
    catch { throw "NSIS download failed: $($editorNsisPin.NsisUrl). $($_.Exception.Message)" }
    if ((Get-FileHash -LiteralPath $editorNsisZip -Algorithm SHA256).Hash -ne $editorNsisPin.NsisSha256) {
        Remove-Item -LiteralPath $editorNsisZip -Force
        throw 'NSIS checksum mismatch.'
    }
    if (Test-Path -LiteralPath $editorNsis) { Remove-Item -LiteralPath $editorNsis -Recurse -Force }
}
if (!(Test-Path -LiteralPath $editorMakensis -PathType Leaf)) {
    $editorNsisStage = Join-Path $editorTools ('nsis-extract-' + [Guid]::NewGuid().ToString('N'))
    try {
        Expand-Archive -LiteralPath $editorNsisZip -DestinationPath $editorNsisStage
        Move-Item -LiteralPath (Join-Path $editorNsisStage $editorNsisPin.NsisRoot) -Destination $editorNsis
    } finally {
        if (Test-Path -LiteralPath $editorNsisStage) { Remove-Item -LiteralPath $editorNsisStage -Recurse -Force }
    }
}

$editorWork = Join-Path $editorTools ('installer-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $editorWork -Force | Out-Null
try {
    # Install and uninstall lists for exactly the files in the bundle, in a stable order.
    [string[]]$editorFiles = @(Get-ChildItem -LiteralPath $editorApp -Recurse -File -Force | ForEach-Object { $_.FullName.Substring($editorApp.Length).TrimStart('\') })
    [Array]::Sort($editorFiles, [StringComparer]::OrdinalIgnoreCase)
    $editorEscape = { param([string]$Text) $Text.Replace('$', '$$') }
    $editorInstall = [Collections.Generic.List[string]]::new()
    $editorUninstall = [Collections.Generic.List[string]]::new()
    $editorDirectories = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    $editorCurrent = $null
    foreach ($editorRelative in $editorFiles) {
        if ($editorRelative.IndexOfAny([char[]]'"`') -ge 0) { throw "Unsupported character in bundle path: $editorRelative" }
        $editorFolder = Split-Path -Parent $editorRelative
        if ($editorFolder -ne $editorCurrent) {
            $editorInstall.Add($(if ($editorFolder) { "SetOutPath `"`$INSTDIR\$(& $editorEscape $editorFolder)`"" } else { 'SetOutPath "$INSTDIR"' }))
            $editorCurrent = $editorFolder
        }
        $editorInstall.Add("File `"$(& $editorEscape (Join-Path $editorApp $editorRelative))`"")
        $editorUninstall.Add("Delete `"`$INSTDIR\$(& $editorEscape $editorRelative)`"")
        while ($editorFolder) {
            [void]$editorDirectories.Add($editorFolder)
            $editorFolder = Split-Path -Parent $editorFolder
        }
    }
    # Deepest folders first; RMDir without /r keeps anything the user added.
    foreach ($editorFolder in $editorDirectories | Sort-Object { ($_ -split '\\').Count }, { $_ } -Descending) {
        $editorUninstall.Add("RMDir `"`$INSTDIR\$(& $editorEscape $editorFolder)`"")
    }
    $editorUtf8 = [Text.UTF8Encoding]::new($false)
    $editorFilesNsh = Join-Path $editorWork 'install-files.nsh'
    $editorUnfilesNsh = Join-Path $editorWork 'uninstall-files.nsh'
    [IO.File]::WriteAllLines($editorFilesNsh, $editorInstall, $editorUtf8)
    [IO.File]::WriteAllLines($editorUnfilesNsh, $editorUninstall, $editorUtf8)

    $editorInstallerName = Get-EditorInstallerName $editorVersion
    $editorInstaller = Join-Path $editorWork $editorInstallerName
    & $editorMakensis /V2 /INPUTCHARSET UTF8 "/DVERSION=$editorVersion" "/DFILES_NSH=$editorFilesNsh" "/DUNFILES_NSH=$editorUnfilesNsh" "/DICON=$(Join-Path $editorDevelopment 'assets\app.ico')" "/DOUT_FILE=$editorInstaller" (Join-Path $editorDevelopment 'installer\simple-video-editor.nsi')
    if ($LASTEXITCODE -ne 0) { throw 'makensis failed.' }
    $editorHash = (Get-FileHash -LiteralPath $editorInstaller -Algorithm SHA256).Hash.ToLowerInvariant()
    "$editorHash  $editorInstallerName" | Set-Content -LiteralPath ($editorInstaller + '.sha256') -Encoding ascii
    Assert-EditorInstaller $editorInstaller $editorVersion
    $editorPublished = if ($PackageDirectory) { [IO.Path]::GetFullPath($PackageDirectory) } else { Join-Path $editorWorkspace 'Releases' }
    Publish-EditorLocalInstaller $editorInstaller $editorPublished $editorVersion
    Assert-EditorCurrentInstaller $editorPublished $editorVersion
    Write-Output "Installer ($($editorFiles.Count) files, not code-signed): $(Join-Path $editorPublished $editorInstallerName)"
} finally {
    $editorCheckedWork = [IO.Path]::GetFullPath($editorWork)
    if (!$editorCheckedWork.StartsWith([IO.Path]::GetFullPath($editorTools) + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Installer cleanup escapes the tools folder.' }
    if (Test-Path -LiteralPath $editorCheckedWork) { Remove-Item -LiteralPath $editorCheckedWork -Recurse -Force }
}
