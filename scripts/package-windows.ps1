# Build the native MSVC installer from the repository root or any other directory.
[CmdletBinding()]
param(
    [ValidateSet('arm64', 'x64')]
    [string]$Architecture = $(if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64' -or $env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }),
    [string]$Compiler = 'ISCC.exe'
)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    if ($Compiler -eq 'ISCC.exe' -and !(Get-Command $Compiler -ErrorAction SilentlyContinue)) {
        $Compiler = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Inno Setup 6\ISCC.exe'
    }
    if (!(Get-Command $Compiler -ErrorAction SilentlyContinue)) {
        throw 'Install Inno Setup 6.7 and put ISCC.exe on PATH or specify -Compiler.'
    }
    $target = if ($Architecture -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
    $flags = 'CARGO_TARGET_' + $target.Replace('-', '_').ToUpperInvariant() + '_RUSTFLAGS'
    $oldFlags = [Environment]::GetEnvironmentVariable($flags)
    [Environment]::SetEnvironmentVariable($flags, "$oldFlags -Ctarget-feature=+crt-static".Trim())
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot read Cargo metadata.' }
    $package = $metadata.packages | Where-Object name -eq 'initd'
    $version = $package.version
    if ($version -notmatch '^\d+\.\d+\.\d+$' -or ($version.Split('.') | Where-Object { [int]$_ -gt 65535 })) {
        throw "Expected a numeric major.minor.patch version with 16-bit components, got $version."
    }
    cargo build --locked --release --target $target --message-format=json-render-diagnostics |
        ForEach-Object {
            $item = $_ | ConvertFrom-Json
            if ($item.package_id -eq $package.id) {
                if ($item.reason -eq 'build-script-executed') { $icon = Join-Path $item.out_dir 'initd.ico' }
                if ($item.executable) { $binary = $item.executable }
            }
        }
    if ($LASTEXITCODE -or !$binary -or !$icon) { throw 'Could not build initd and its icon.' }
    $dest = New-Item -ItemType Directory -Force -Path 'build/rust'
    & $Compiler /Q "/O$($dest.FullName)" "/DReleaseVersion=$version" "/DArch=$Architecture" "/DAppExe=$binary" "/DAppIcon=$icon" "$PSScriptRoot\installer\windows.iss"
    if ($LASTEXITCODE) { throw 'Inno Setup failed.' }
    Get-Item "$dest\initd-$version-windows-$Architecture-setup.exe"
} finally {
    if ($flags) { [Environment]::SetEnvironmentVariable($flags, $oldFlags) }
    Pop-Location
}
