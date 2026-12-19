# Exercise real Inno Setup installs with an isolated registration, shortcut and folder.
param(
    [string]$Compiler = 'ISCC.exe',
    [ValidateSet('arm64', 'x64')]
    [string]$Architecture = $(if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64' -or $env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' })
)
$ErrorActionPreference = 'Stop'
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

function Invoke-SetupTest([string]$file, [string]$action, [bool]$success = $true) {
    $log = "$temp\$action.log"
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
function Invoke-BriefLockTest([string]$file, [string]$action) {
    $log = "$temp\$action.log"
    $ready = "$temp\$action.ready"
    if (Test-Path $log) { Remove-Item -LiteralPath $log }
    $holder = Start-Job -ArgumentList "$app\initd.exe", $log, $ready -ScriptBlock {
        param($exe, $log, $ready)
        $ErrorActionPreference = 'Stop'
        $lock = [IO.File]::OpenRead($exe)
        try {
            Set-Content -LiteralPath $ready -Value 'locked'
            $timer = [Diagnostics.Stopwatch]::StartNew()
            while ($timer.Elapsed.TotalSeconds -lt 60) {
                if ((Test-Path $log) -and (Select-String -Quiet -SimpleMatch 'initd waiting for initd.exe' $log)) {
                    Start-Sleep -Milliseconds 500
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
        Write-Output "Passed transient lock during $action"
    } finally { Remove-Job $holder -Force }
}

function Assert-Uninstalled {
    if ((Test-Path $key) -or (Test-Path $shortcut) -or (Test-Path "$app\initd.exe") -or
        (Test-Path "$app\LICENSE.txt") -or (Test-Path "$app\THIRD-PARTY.txt") -or (Test-Path "$app\COPYRIGHT-library.html") -or
        (Get-Content "$app\keep.txt") -ne 'unrelated') { throw 'Uninstall validation failed.' }
}

try {
    foreach ($version in '0.2.9', '0.2.10') {
        & $Compiler /Q "/O$temp" "/F$version" "/DProductId=$id" "/DReleaseVersion=$version" "/DArch=$Architecture" "/DRustNotice=$rustNotice" "/DAppExe=$source" "/DAppIcon=$($icon.FullName)" "$PSScriptRoot\windows.iss"
        if ($LASTEXITCODE) { throw 'Compilation failed.' }
    }
    Invoke-SetupTest "$temp\0.2.9.exe" Install
    Set-Content "$app\keep.txt" 'unrelated'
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

    Invoke-SetupTest "$temp\0.2.9.exe" Install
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
    Invoke-BriefLockTest "$temp\0.2.9.exe" Repair
    Invoke-BriefLockTest "$temp\0.2.10.exe" Update
    if ((Get-ItemProperty $key).DisplayVersion -ne '0.2.10') { throw 'Update did not commit' }
    Invoke-BriefLockTest $uninstaller Uninstall
    Assert-Uninstalled
} finally {
    if (Test-Path $uninstaller) { Invoke-SetupTest $uninstaller Cleanup }
}
if ($temp.FullName -eq [IO.Path]::GetFullPath((Join-Path ([IO.Path]::GetTempPath()) $id))) {
    Remove-Item -LiteralPath $temp.FullName -Recurse -Force
}
