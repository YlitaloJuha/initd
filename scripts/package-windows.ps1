# Build the native MSVC installer from the repository root or any other directory.
[CmdletBinding()]
param(
    [ValidateSet('arm64', 'x64')]
    [string]$Architecture = $(if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64' -or $env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }),
    [string]$Compiler = 'ISCC.exe',
    [string]$SigningThumbprint,
    [uri]$TimestampServer
)
$ErrorActionPreference = 'Stop'
function Sign-ReleaseFile([string]$File) {
    if (!$SigningThumbprint) { return }
    & signtool.exe sign /sha1 $SigningThumbprint /fd SHA256 /tr $TimestampServer.AbsoluteUri /td SHA256 $File
    if ($LASTEXITCODE) { throw 'Signing failed.' }
    & signtool.exe verify /pa /all $File
    if ($LASTEXITCODE) { throw 'Signature verification failed.' }
    $signature = Get-AuthenticodeSignature -LiteralPath $File
    if ($signature.SignerCertificate.Thumbprint -ne $SigningThumbprint -or !$signature.TimeStamperCertificate) {
        throw 'Unexpected signer or missing timestamp.'
    }
}
if ($SigningThumbprint -and (!$TimestampServer -or !$TimestampServer.IsAbsoluteUri)) {
    throw 'Specify a timestamp server for signing.'
}
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    if ($Compiler -eq 'ISCC.exe' -and !(Get-Command $Compiler -ErrorAction SilentlyContinue)) {
        $Compiler = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Inno Setup 6\ISCC.exe'
    }
    if (!(Get-Command $Compiler -ErrorAction SilentlyContinue)) {
        throw 'Install Inno Setup 6.7 and put ISCC.exe on PATH or specify -Compiler.'
    }
    $checks = Get-Content -LiteralPath 'licenses/release.sha256'
    if (!$checks) { throw 'Missing release notice checksums.' }
    foreach ($line in $checks) {
        if ($line -notmatch '^([0-9a-f]{64})  (.+)$' -or
            (Get-FileHash -Algorithm SHA256 -LiteralPath $Matches[2]).Hash -ne $Matches[1]) {
            throw 'Refresh and review installer notices with python3 scripts/release-notices.py'
        }
    }
    $rustNotice = Join-Path (rustc --print sysroot) 'share/doc/rust/COPYRIGHT-library.html'
    if ($LASTEXITCODE -or !(Get-Item -LiteralPath $rustNotice).Length) { throw 'Missing Rust notices.' }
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
    # Panic messages name source files. Keep the account name out of their paths.
    $paths = "target.$target.rustflags=['--remap-path-prefix=$HOME=~']"
    cargo build --config $paths --locked --release --target $target --message-format=json-render-diagnostics |
        ForEach-Object {
            $item = $_ | ConvertFrom-Json
            if ($item.package_id -eq $package.id) {
                if ($item.reason -eq 'build-script-executed') { $icon = Join-Path $item.out_dir 'initd.ico' }
                if ($item.executable) { $binary = $item.executable }
            }
        }
    if ($LASTEXITCODE -or !$binary -or !$icon) { throw 'Could not build initd and its icon.' }
    $dest = New-Item -ItemType Directory -Force -Path 'build/rust'
    $stage = New-Item -ItemType Directory -Path (Join-Path $dest.FullName ([guid]::NewGuid().ToString()))
    Copy-Item -LiteralPath $binary -Destination $stage.FullName
    $binary = Join-Path $stage.FullName 'initd.exe'
    Sign-ReleaseFile $binary
    & $Compiler /Q "/O$($stage.FullName)" "/DReleaseVersion=$version" "/DArch=$Architecture" "/DRustNotice=$rustNotice" "/DAppExe=$binary" "/DAppIcon=$icon" "$PSScriptRoot\installer\windows.iss"
    if ($LASTEXITCODE) { throw 'Inno Setup failed.' }
    $name = "initd-$version-windows-$Architecture-setup.exe"
    $setup = Join-Path $stage.FullName $name
    Sign-ReleaseFile $setup
    $hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash
    Move-Item -LiteralPath $setup -Destination "$dest\$name" -Force
    Set-Content -LiteralPath "$dest\$name.sha256" -Value "$hash  $name" -Encoding ASCII
    Get-Item "$dest\$name"
} finally {
    if ($stage) { Remove-Item -LiteralPath $stage.FullName -Recurse -Force }
    if ($flags) { [Environment]::SetEnvironmentVariable($flags, $oldFlags) }
    Pop-Location
}
