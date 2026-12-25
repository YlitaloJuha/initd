# Exercise real Inno Setup installs with an isolated registration, shortcut and folder.
param(
    [string]$Compiler = 'ISCC.exe',
    [ValidateSet('arm64', 'x64')]
    [string]$Architecture = $(if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64' -or $env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' })
)
$ErrorActionPreference = 'Stop'
# Silent runs skip postinstall actions. Guard the interactive launch path too.
if (Select-String -Quiet -Path "$PSScriptRoot\windows.iss" -Pattern '^\s*Filename:\s*"\{app\}\\initd\.exe"') {
    throw 'Launch initd from Start so it does not inherit installer restrictions on Codex junctions.'
}
$target = if ($Architecture -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$metadata = cargo metadata --format-version 1 --no-deps --locked --manifest-path "$PSScriptRoot\..\..\Cargo.toml" | ConvertFrom-Json
$rustNotice = Join-Path (rustc --print sysroot) 'share/doc/rust/COPYRIGHT-library.html'
$credits = "$PSScriptRoot\..\..\licenses\THIRD-PARTY.txt"
$release = Join-Path $metadata.target_directory "$target\release"
$source = Join-Path $release 'initd.exe'
$icon = Get-ChildItem $release -Filter initd.ico -Recurse | Select-Object -First 1
if (!$icon -or !(Test-Path $source)) { throw 'Build the Windows installer before running this test.' }
$id = 'initd-test-' + [guid]::NewGuid().ToString()
$temp = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) $id)
$app = Join-Path $temp 'Installed app'
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$($id)_is1"
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) "$id.lnk"
$uninstaller = "$app\unins000.exe"
# initd writes these before its first notification.
$activator = [guid]::NewGuid().ToString().ToUpper()
$notices = "HKCU:\Software\Classes\AppUserModelId\$id", "HKCU:\Software\Classes\CLSID\{$activator}"

function Invoke-SetupTest([string]$file, [string]$action, [bool]$success = $true) {
    $log = "$temp\$action.log"
    if (Test-Path $log) { Move-Item -LiteralPath $log -Destination "$log.$([guid]::NewGuid())" }
    $process = Start-Process -FilePath $file -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=""$app"" /LOG=""$log""" -WindowStyle Hidden -Wait -PassThru
    try { $code = $process.ExitCode } finally { $process.Dispose() }
    if (($code -eq 0) -ne $success) { throw "$action failed. See $log" }
    if ($action -in 'Install','Update','Repair') {
        if (!(Select-String -Quiet -SimpleMatch "initd action: $action" $log) -or
            (Get-FileHash "$app\LICENSE.txt").Hash -ne (Get-FileHash "$PSScriptRoot\..\..\LICENSE").Hash -or
            (Get-FileHash "$app\THIRD-PARTY.txt").Hash -ne (Get-FileHash $credits).Hash -or
            (Get-FileHash "$app\COPYRIGHT-library.html").Hash -ne (Get-FileHash $rustNotice).Hash -or
            !(Test-Path $shortcut) -or (Get-FileHash "$app\initd.exe").Hash -ne (Get-FileHash $source).Hash) {
            throw "$action failed to restore the expected files or select the correct mode. See $log"
        }
    }
    Write-Output "Passed $action"
}

# Release the handle only after the actual installer has detected contention.
# Keep Start-Process -Wait in the foreground so the uninstaller's child also exits.
function Invoke-LockRecoveryTest([string]$file, [string]$action, [switch]$BackgroundReader, [switch]$SelfRemoval, [int]$HoldMs = 500) {
    $lockedFile = if ($SelfRemoval -or $BackgroundReader) { $uninstaller } else { "$app\initd.exe" }
    $marker = if ($SelfRemoval) {
        'initd waiting for uninstaller removal'
    } elseif ($BackgroundReader) {
        'initd waiting for background reader of ' + [IO.Path]::GetFileName($lockedFile)
    } else { 'initd waiting for initd.exe' }
    $log = "$temp\$action.log"
    $ready = "$temp\$action.ready"
    if (Test-Path $ready) { Remove-Item -LiteralPath $ready }
    if (Test-Path $log) { Move-Item -LiteralPath $log -Destination "$log.$([guid]::NewGuid())" }
    $holder = Start-Job -ArgumentList $lockedFile, $log, $ready, $marker, $BackgroundReader.IsPresent, $HoldMs -ScriptBlock {
        param($exe, $log, $ready, $marker, $reader, $holdMs)
        $ErrorActionPreference = 'Stop'
        $share = [IO.FileShare]::Read
        if ($reader) { $share = $share -bor [IO.FileShare]::Delete }
        $lock = [IO.File]::Open($exe, 'Open', 'Read', $share)
        try {
            Set-Content -LiteralPath $ready -Value 'locked'
            $timer = [Diagnostics.Stopwatch]::StartNew()
            while ($timer.Elapsed.TotalSeconds -lt 60) {
                if ((Test-Path $log) -and (Select-String -Quiet -SimpleMatch $marker $log)) {
                    Start-Sleep -Milliseconds $holdMs
                    return
                }
                Start-Sleep -Milliseconds 50
            }
            throw 'The installer never reported the held lock.'
        } finally { $lock.Dispose() }
    }
    try {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        while (!(Test-Path $ready)) {
            if ($timer.Elapsed.TotalSeconds -ge 30 -or $holder.State -in 'Failed','Stopped','Completed') {
                throw "Failed to acquire temporary lock for $action"
            }
            Start-Sleep -Milliseconds 50
        }
        Invoke-SetupTest $file $action
        if (!(Wait-Job $holder -Timeout 10) -or $holder.State -ne 'Completed') {
            throw "$action did not recover from the temporary lock."
        }
        Receive-Job $holder -ErrorAction Stop
        Write-Output "Passed lock recovery during $action ($marker)"
    } finally { Remove-Job $holder -Force }
}

function Assert-Uninstalled {
    if ((Test-Path $key) -or ((Test-Path $notices) -contains $true) -or (Test-Path $shortcut) -or (Test-Path "$app\initd.exe") -or
        (Test-Path "$app\LICENSE.txt") -or (Test-Path "$app\THIRD-PARTY.txt") -or (Test-Path "$app\COPYRIGHT-library.html") -or
        (Get-Content "$app\keep.txt") -ne 'unrelated') { throw 'Uninstall validation failed.' }
}

try {
    foreach ($version in '0.2.9', '0.2.10') {
        & $Compiler /Q "/O$temp" "/F$version" "/DProductId=$id" "/DActivator=$activator" "/DReleaseVersion=$version" "/DArch=$Architecture" "/DRustNotice=$rustNotice" "/DAppExe=$source" "/DAppIcon=$($icon.FullName)" "$PSScriptRoot\windows.iss"
        if ($LASTEXITCODE) { throw 'Compilation failed.' }
    }
    Invoke-SetupTest "$temp\0.2.9.exe" Install
    Set-Content "$app\keep.txt" 'unrelated'
    # As initd does. Installing alone must not make them.
    if ((Test-Path $notices) -contains $true) { throw 'Setup registered notifications.' }
    New-Item -Path $notices[0] -Force | Out-Null
    New-Item -Path "$($notices[1])\LocalServer32" -Force -Value 'initd test' | Out-Null
    Set-Content "$app\initd.exe" 'broken'
    Set-Content "$app\THIRD-PARTY.txt" 'broken'
    Remove-Item -LiteralPath "$app\COPYRIGHT-library.html"
    Remove-Item -LiteralPath $shortcut
    Invoke-SetupTest "$temp\0.2.9.exe" Repair
    $lock = [IO.File]::OpenRead("$app\initd.exe")
    try {
        Invoke-SetupTest "$temp\0.2.10.exe" LockedUpdate $false
        Invoke-SetupTest $uninstaller LockedUninstall $false
    } finally { $lock.Dispose() }
    $lock = [IO.File]::OpenRead($uninstaller)
    try {
        Invoke-SetupTest "$temp\0.2.10.exe" LockedUninstaller $false
        if ((Get-ItemProperty $key).DisplayVersion -ne '0.2.9' -or
            !(Test-Path $shortcut) -or
            !(Select-String -Quiet -SimpleMatch 'Close the previous initd uninstaller' "$temp\LockedUninstaller.log")) {
            throw 'Update did not stop safely before overwriting the locked uninstaller.'
        }
    } finally { $lock.Dispose() }
    Invoke-SetupTest "$temp\0.2.10.exe" Update
    Invoke-SetupTest "$temp\0.2.9.exe" Downgrade $false
    if ((Get-ItemProperty $key).DisplayVersion -ne '0.2.10') { throw 'Unexpected installed version' }
    Invoke-SetupTest $uninstaller Uninstall
    Assert-Uninstalled
    if (Test-Path $uninstaller) { throw 'Uninstaller remained after ordinary removal.' }

    Invoke-SetupTest "$temp\0.2.10.exe" Install
    Invoke-LockRecoveryTest $uninstaller Uninstall -SelfRemoval
    Assert-Uninstalled
    if ((Test-Path $uninstaller) -or
        !(Select-String -Quiet -SimpleMatch 'initd removed its delayed uninstaller' "$temp\Uninstall.log")) {
        throw 'A temporary reader left the active uninstaller behind.'
    }

    # Hold beyond the old ten-second retry window, measured from the first
    # failed self-removal attempt, independent of Inno's own retry timing.
    Invoke-SetupTest "$temp\0.2.10.exe" Install
    Invoke-LockRecoveryTest $uninstaller LongReader -SelfRemoval -HoldMs 12000
    Assert-Uninstalled
    if ((Test-Path $uninstaller) -or
        !(Select-String -Quiet -SimpleMatch 'initd removed its delayed uninstaller' "$temp\LongReader.log")) {
        throw 'A prolonged reader left the active uninstaller behind.'
    }

    # Inno reserves occupied slots. Simulate an orphaned executable still
    # held open by Windows after removing the corresponding uninstall log.
    if (Test-Path "$app\unins000.dat") { throw 'Stale uninstall data after removal.' }
    if (!(Test-Path $uninstaller)) { Set-Content $uninstaller 'orphan' }
    $orphan = [IO.File]::OpenRead($uninstaller)
    try {
        Invoke-SetupTest "$temp\0.2.9.exe" Install
        $uninstaller = "$app\unins001.exe"
        if ((Get-ItemProperty $key).UninstallString -ne ('"' + $uninstaller + '"') -or
            !(Test-Path "$app\unins001.dat")) { throw 'Wrong registered uninstaller after reinstall.' }
        Write-Output 'Passed reinstall with locked orphan'
        Invoke-LockRecoveryTest "$temp\0.2.9.exe" Repair -BackgroundReader
    } finally { $orphan.Dispose() }
    $binary = Get-Item "$app\initd.exe"
    $binary.IsReadOnly = $true
    try {
        Invoke-SetupTest "$temp\0.2.9.exe" AccessDenied $false
        if (!(Select-String -Quiet -SimpleMatch 'Cannot replace or remove initd.exe' "$temp\AccessDenied.log") -or
            (Get-ItemProperty $key).DisplayVersion -ne '0.2.9' -or
            (Get-FileHash $binary.FullName).Hash -ne (Get-FileHash $source).Hash) {
            throw 'Expected an access error without changing the existing install.'
        }
    } finally { $binary.IsReadOnly = $false }
    Set-Content "$app\THIRD-PARTY.txt" 'damaged'
    Invoke-LockRecoveryTest "$temp\0.2.9.exe" Repair
    Invoke-LockRecoveryTest "$temp\0.2.10.exe" Update
    if ((Get-ItemProperty $key).DisplayVersion -ne '0.2.10') { throw 'Update did not commit' }
    Invoke-LockRecoveryTest $uninstaller Uninstall
    Assert-Uninstalled
    if ((Get-Content "$app\unins000.exe") -ne 'orphan') {
        throw 'Removal touched an unrelated uninstaller slot.'
    }
} finally {
    foreach ($entry in $notices) { if (Test-Path $entry) { Remove-Item -LiteralPath $entry -Recurse } }
    # An orphan has no uninstall data. Never execute it during cleanup.
    if ((Test-Path $key) -and (Test-Path $uninstaller) -and
        (Test-Path ([IO.Path]::ChangeExtension($uninstaller, '.dat')))) {
        Invoke-SetupTest $uninstaller Cleanup
    }
}
if ($temp.FullName -eq [IO.Path]::GetFullPath((Join-Path ([IO.Path]::GetTempPath()) $id))) {
    Remove-Item -LiteralPath $temp.FullName -Recurse -Force
}
